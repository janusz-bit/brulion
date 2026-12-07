//! UI-free workspace operations logic (`src/app/shell/`), Phase 7 of `docs/RUST.md` — shared
//! backend for Tauri v2, WASM, and Qt.
//!
//! Each module ports one self-contained shell controller or session without Qt, QML, or an async
//! runtime (R7): filesystem, vault, clock, timers, OS keyring/notifier, HTTP/AI transport, and
//! background worker execution enter through narrow traits or job/result enums, and Qt signals
//! become typed events returned by `take_events()`.
//!
//! | Module | C++ (`src/app/shell/`) | What |
//! |---|---|---|
//! | [`aireportdraft`] | `aireportdraft.h/.cpp` | AI abuse report draft, reason labels, and mailto/GitHub URL builder |
//! | [`automation`] | `appautomation.cpp` | `brulion://` URL automation dispatch, pending queue, per-notebook keys, confirmation flow, and link builders |
//! | [`cleanupselection`] | `cleanupselection.h/.cpp` | Multi-selection state for the Cleanup view (notes + attachments) |
//! | [`encryptedpagehost`] | `encryptedpagehost.h/.cpp` | Open encrypted page coordinator (optimistic CAS save, foreign-change lockout, lock/close) |
//! | [`notebookdictionary`] | `notebookdictionary.h/.cpp` | Per-notebook custom spellcheck word list (`.brulion/dictionary.txt`) |
//! | [`replacesession`] | `replacesession.h/.cpp` | Notebook-wide find & replace session (debounced scan, rows, tick toggles, apply, undo) |
//! | [`workspacebackups`] | `workspacebackups.h/.cpp` | Automatic/manual backups, schedule, pruning, restore plan/safety backup/apply, browser deferred storage |
//! | [`workspacecomments`] | `workspacecomments.h/.cpp` | Note margin comments store (`comments.json` + orphan scan) |
//! | [`workspaceencryption`] | `workspaceencryption.h/.cpp` | Notebook encryption keys, keyring/idle lock, encrypt/decrypt/rekey, encrypted fragments |
//! | [`workspacereminders`] | `workspacereminders.h/.cpp` | Due/missed/upcoming task & calendar reminders, snooze/complete, OS notifications |
//! | [`writingsession`] | `writingsession.h/.cpp` | Inline AI writing assistant session (rewrite, summarize, continue, streaming partials) |

#![forbid(unsafe_code)]

pub mod aireportdraft;
pub mod automation;
pub mod cleanupselection;
pub mod encryptedpagehost;
pub mod notebookdictionary;
pub mod replacesession;
pub mod workspacebackups;
pub mod workspacecomments;
pub mod workspaceencryption;
pub mod workspacereminders;
pub mod writingsession;

pub use aireportdraft::{AiReportBuildInfo, AiReportDraft, AiReportDraftEvent};
pub use automation::{
    AppStatus, AutomationController, AutomationEvent, AutomationHost, ChatPartnerInfo,
    ConfirmResult, MAX_WAITING_URIS, POLICY_SETTING_KEY, PendingAutomationInfo, VaultWriter,
    automation_error_text, callback_allowed, known_notebooks,
};
pub use cleanupselection::{CleanupFile, CleanupSelection, CleanupSelectionEvent};
pub use encryptedpagehost::{EncryptedPageHost, PageFileHost};
pub use notebookdictionary::{DictionaryEvent, DictionarySettings, NotebookDictionary};
pub use replacesession::{
    ReplaceEvent, ReplaceRow, ReplaceRowKind, ReplaceSession, SCAN_DEBOUNCE_MS, SLICE_MS,
};
pub use workspacebackups::{
    BackupAttachment, BackupEvent, BackupFailure, BackupMessageKind, BackupPhase, BackupPlatform,
    BackupRow, BackupStatus, BackupTimerState, BackupWorkJob, BackupWorkResult,
    DEFAULT_FIRST_CHECK_MS, DEFAULT_PERIOD_MS, DefaultBackupPlatform, KEY_ENABLED, KEY_FOLDER,
    KEY_INTERVAL, KEY_KEEP, KEY_LAST, KEY_RESTORING, KEY_STATUS, KeepChoice, PROGRESS_MS,
    RESTORE_MARGIN_BYTES, RestorePlanSummary, RestoreSource, STORED_TIMEOUT_MS, WorkspaceBackups,
    format_data_size,
};
pub use workspacecomments::{
    AUTHOR_SETTING_KEY, CommentRow, CommentThreadRow, CommentsEvent, CommentsSettings,
    WorkspaceComments,
};
pub use workspaceencryption::{
    DEFAULT_LOCK_MINUTES, EncryptionEvent, EncryptionHost, EncryptionJob, EncryptionJobResult,
    EncryptionSettings, FragmentInfo, LOCK_MINUTES_SETTING_KEY, PageInfo, PageSession,
    PageWriteResult, REMEMBER_PASSWORDS_SETTING_KEY, WorkspaceEncryption,
};
pub use workspacereminders::{
    BackgroundCheckInfo, EVENT_NOTIFICATION_PREFIX, MAX_UPCOMING, NotificationRow,
    PROVISIONAL_ID_PREFIX, ReminderRoute, RemindersEnv, RemindersEvent, WorkspaceReminders,
};
pub use writingsession::{
    BlocksTarget, InlineTarget, PARTIAL_TIMER_MS, RgbaColor, SourceTarget, WritingEvent,
    WritingHost, WritingSession, WritingStartParams,
};
