//! Page comments in a shared notebook (`src/app/shell/workspacecomments.h/.cpp`): manages comment
//! threads over [`brulion_comments::CommentStore`], author settings, page rename tracking,
//! resolving, and author-restricted deletion.

use brulion_comments::{Comment, CommentStore, is_comment_path};
use brulion_dates::{DateSpec, Time, TimeZone, format_human, ui_locale_or};
use brulion_util::paths;
use brulion_vault::{ChangeType, Vault, VaultChange};
use jiff::civil::DateTime;

/// Settings key for the device's comment author name (`AppSettings`).
pub const AUTHOR_SETTING_KEY: &str = "comments/author";

/// Clock closure returning the current local wall-clock date-time.
pub type CommentsClock = Box<dyn Fn() -> DateTime>;

/// Host access to the comment author setting and default system username.
pub trait CommentsSettings {
    fn get_author(&self) -> Option<String>;
    fn set_author(&mut self, author: &str);

    /// Fallback system username when no author has been configured (`USER` / `USERNAME`).
    fn system_user(&self) -> Option<String> {
        std::env::var("USER")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| std::env::var("USERNAME").ok())
    }
}

/// One comment entry as presented to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommentRow {
    pub id: String,
    pub author: String,
    pub when: String,
    pub text: String,
    pub block: String,
    pub resolved: bool,
    pub mine: bool,
}

/// One comment thread with its replies, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommentThreadRow {
    pub id: String,
    pub author: String,
    pub when: String,
    pub text: String,
    pub block: String,
    pub resolved: bool,
    pub mine: bool,
    pub replies: Vec<CommentRow>,
}

/// Signals emitted by [`WorkspaceComments`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentsEvent {
    Changed,
    AuthorChanged,
}

/// Workspace-level comment manager (`brulion::shell::WorkspaceComments`).
pub struct WorkspaceComments {
    clock: CommentsClock,
    zone: TimeZone,
    language: String,
    events: Vec<CommentsEvent>,
}

impl std::fmt::Debug for WorkspaceComments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceComments")
            .field("language", &self.language)
            .finish_non_exhaustive()
    }
}

impl WorkspaceComments {
    /// Creates a comments manager using `clock` and local time zone `zone` (default UI language
    /// `"en"`, matching the C++ class).
    pub fn new(clock: CommentsClock, zone: TimeZone) -> Self {
        Self {
            clock,
            zone,
            language: "en".to_owned(),
            events: Vec::new(),
        }
    }

    pub fn set_clock(&mut self, clock: CommentsClock) {
        self.clock = clock;
    }

    pub fn set_language(&mut self, language: impl Into<String>) {
        self.language = language.into();
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    /// Notifies listeners that settings access was wired (`setSettingsAccess`).
    pub fn notify_settings_changed(&mut self) {
        self.events.push(CommentsEvent::AuthorChanged);
    }

    /// The device's author name: configured setting, else system user, else `"Brulion"`.
    pub fn author(&self, settings: &dyn CommentsSettings) -> String {
        if let Some(saved) = settings.get_author() {
            let trimmed = saved.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
        if let Some(user) = settings.system_user() {
            let trimmed = user.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
        "Brulion".to_owned()
    }

    pub fn set_author(&mut self, settings: &mut dyn CommentsSettings, author: &str) {
        settings.set_author(author.trim());
        self.events.push(CommentsEvent::AuthorChanged);
    }

    /// Handles vault change batches: moves comments along with renamed Markdown pages and emits
    /// [`CommentsEvent::Changed`] when any comment file was affected.
    pub fn on_vault_changed(&mut self, mut vault: Option<&mut Vault>, changes: &[VaultChange]) {
        let mut ours = false;
        for change in changes {
            let followed = if let Some(v) = vault.as_deref_mut() {
                self.follow_page(v, change)
            } else {
                false
            };
            if followed || is_comment_path(&change.path) || is_comment_path(&change.old_path) {
                ours = true;
            }
        }
        if ours {
            self.events.push(CommentsEvent::Changed);
        }
    }

    /// Threads of `path`, oldest first.
    pub fn threads(
        &self,
        vault: Option<&mut Vault>,
        settings: &dyn CommentsSettings,
        path: &str,
    ) -> Vec<CommentThreadRow> {
        let Some(vault) = vault else {
            return Vec::new();
        };
        let mut store = CommentStore::new(vault, self.zone.clone());
        let current_author = self.author(settings);
        let now = (self.clock)();
        store
            .threads(&paths::normalize(path))
            .into_iter()
            .map(|thread| {
                let first = self.row_of(&thread.first, &current_author, now);
                let replies = thread
                    .replies
                    .iter()
                    .map(|r| self.row_of(r, &current_author, now))
                    .collect();
                CommentThreadRow {
                    id: first.id,
                    author: first.author,
                    when: first.when,
                    text: first.text,
                    block: first.block,
                    resolved: first.resolved,
                    mine: first.mine,
                    replies,
                }
            })
            .collect()
    }

    /// Total comments on `path`.
    pub fn count(&self, vault: Option<&mut Vault>, path: &str) -> usize {
        let Some(vault) = vault else {
            return 0;
        };
        let mut store = CommentStore::new(vault, self.zone.clone());
        store.count(&paths::normalize(path))
    }

    /// Number of unresolved threads on `path`.
    pub fn open_count(&self, vault: Option<&mut Vault>, path: &str) -> usize {
        let Some(vault) = vault else {
            return 0;
        };
        let mut store = CommentStore::new(vault, self.zone.clone());
        store.open_threads(&paths::normalize(path))
    }

    /// Adds a comment on `path` (`block` empty = page-level, `reply_to` empty = new thread).
    pub fn add(
        &self,
        vault: Option<&mut Vault>,
        settings: &dyn CommentsSettings,
        path: &str,
        text: &str,
        block: &str,
        reply_to: &str,
    ) -> bool {
        let Some(vault) = vault else {
            return false;
        };
        let mut store = CommentStore::new(vault, self.zone.clone());
        let author = self.author(settings);
        let now = (self.clock)();
        store
            .add(&paths::normalize(path), block, &author, text, reply_to, now)
            .is_some()
    }

    /// Marks the thread of `id` resolved or open again.
    pub fn set_resolved(&self, vault: Option<&mut Vault>, id: &str, resolved: bool) -> bool {
        let Some(vault) = vault else {
            return false;
        };
        let mut store = CommentStore::new(vault, self.zone.clone());
        store.set_resolved(id, resolved)
    }

    /// Removes a comment by `id`, only if its author matches this device's [`Self::author`].
    pub fn remove(
        &self,
        vault: Option<&mut Vault>,
        settings: &dyn CommentsSettings,
        id: &str,
    ) -> bool {
        let Some(vault) = vault else {
            return false;
        };
        let current_author = self.author(settings);
        let mut store = CommentStore::new(vault, self.zone.clone());
        let owned = store
            .all()
            .into_iter()
            .find(|c| c.id == id)
            .is_some_and(|c| c.author == current_author);
        owned && store.remove(id)
    }

    /// Drains pending events since the last call.
    pub fn take_events(&mut self) -> Vec<CommentsEvent> {
        std::mem::take(&mut self.events)
    }

    fn follow_page(&self, vault: &mut Vault, change: &VaultChange) -> bool {
        let is_page = change.kind == ChangeType::Renamed
            && paths::is_markdown(&change.path)
            && !is_comment_path(&change.path);
        if !is_page {
            return false;
        }
        let mut store = CommentStore::new(vault, self.zone.clone());
        store.follow_rename(&change.old_path, &change.path) > 0
    }

    fn row_of(&self, comment: &Comment, current_author: &str, now: DateTime) -> CommentRow {
        let when = comment
            .created
            .map(|created| {
                let spec = DateSpec::new(
                    created.date(),
                    Some(Time::constant(created.hour(), created.minute(), 0, 0)),
                );
                format_human(&spec, ui_locale_or(&self.language), Some(now.date()))
            })
            .unwrap_or_default();
        let text = comment.text.trim_end_matches('\n').to_owned();
        CommentRow {
            id: comment.id.clone(),
            author: comment.author.clone(),
            when,
            text,
            block: comment.block.clone(),
            resolved: comment.resolved,
            mine: comment.author == current_author,
        }
    }
}
