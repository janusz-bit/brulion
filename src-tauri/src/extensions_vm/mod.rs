//! Live sandboxed Luau Extensions VM (`brulion-extensions::Engine` + `NotebookHost`), built-in
//! extensions execution (`silownia`, `nawyki`, `fiszki`, `asystent`) plus user vault `.luau` /
//! extension pages, declarative `viewtree` AST serialization, interactive Luau console, and
//! offline Gym Log exercise catalog search (`exercises.json` + localized PL/EN instructions).
//!
//! Security and threading invariants:
//! All Luau scripts execute strictly through `brulion_extensions::Engine` with bounded heap and
//! per-call timeout limits (never raw `mlua` unrestricted stdlib). Because the Luau VM and
//! `NotebookHost` are `!Send`, a single lazily spawned worker thread owns the active `VmSession`
//! and serves requests over `std::sync::mpsc`, keeping Tauri's async executor non-blocking on
//! both desktop and Android.
//!
//! Which code runs: a built-in runs unless it is switched off. Code that comes from the notebook
//! — a WASM plugin note (`wasm:<path>`), a Luau extension page (`page:<path>`), a `.luau` file
//! (`file:<path>`), a page that replaces a built-in, a page another one `require`s — is never
//! loaded, not even its top level, unless it is switched on (off by default) and the version on
//! disk is the one approved on this device (`.brulion/ext-approvals.json`, written by
//! `extensions.approveVersion`). What is switched off or loses its approval is unloaded, and
//! every call into it is refused. The ids are those of `extensions.list`, whose switches arrive
//! with each request. `.brulion/` is the notebook's device-local folder: the approvals and a
//! built-in's edited source (`.brulion/extensions/<id>.luau`) are trusted as the device's own.
//!
//! Calls that wait: a question (`brulion.ask`, `choose`, `form`) goes back to the window and is
//! answered by a later request; `brulion.ai` gives the worker's thread back too and is answered
//! by `extensions_ai.rs` over the network, so the VM serves other calls while a model writes.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use brulion_extensions::Limits;
use brulion_extensions::VariantMap;
use brulion_extensions::builtin::builtin_extensions;

mod app_bridge;
mod app_settings;
mod calls;
mod commands;
mod convert;
mod dto;
mod policy;
mod session;
mod session_calls;
mod session_discovery;
mod session_live;
mod session_reactions;
#[cfg(test)]
pub(crate) mod tests;
mod worker;

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) use self::app_bridge::apply_pending_app_actions;
pub(crate) use self::calls::ReactionRound;
// Re-export Tauri commands via glob so `#[tauri::command]` macro-generated `__cmd__*` and
// `__tauri_command_name_*` items remain visible to `tauri::generate_handler!` in `lib.rs`.
pub use self::commands::*;
pub(crate) use self::commands::{ai_model_info, show_extension_writes};
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) use self::commands::list_blocking;
pub use self::dto::*;
pub use self::session::VmNotebook;
pub use self::worker::{ExtensionsVmRuntime, search_exercises};
// Keep crate-visible types reachable at `extensions_vm::{PendingAppAction, WaitingReaction}`
// even when callers currently access them through DTO/ReactionRound fields.
#[allow(unused_imports)]
pub(crate) use self::app_bridge::PendingAppAction;
#[allow(unused_imports)]
pub(crate) use self::calls::WaitingReaction;

/// Hidden sandboxed extension environment used for interactive Luau Console evaluation.
const CONSOLE_EXT_ID: &str = "*console*";

/// Default sandbox limits for normal extension loads, view renders, and actions.
const DEFAULT_VM_LIMITS: Limits = Limits {
    timeout_ms: 5000,
    memory_bytes: 64 << 20,
};

/// Tighter sandbox time limit for interactive console snippets.
const CONSOLE_VM_LIMITS: Limits = Limits {
    timeout_ms: 2000,
    memory_bytes: 64 << 20,
};

/// Maximum captured log lines per VM call.
const MAX_CAPTURE_LOGS: usize = 200;

/// Maximum persisted lines kept in the monotonic Luau console ring buffer (`app console`).
const MAX_CONSOLE_RING: usize = 2000;

/// Maximum formatted output bytes returned from console or command execution.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;

/// The most `brulion.ai` calls one extension may have waiting for the model at a time.
const MAX_AI_WAITING: usize = 4;

/// The most times one command or action asks the model before it ends (a chat with tools asks
/// many times; a loop must not go on asking, and paying, for ever).
const MAX_AI_ROUNDS: u32 = 64;

/// How long the reactions hold the VM's thread at a time: the other requests come in between.
const REACTIONS_SLICE: Duration = Duration::from_millis(250);

/// The key of the device state that keeps whose reactions were stopped.
const STOPPED_KEY: &str = "extensions/reactions-stopped";
/// What the reactions of one extension may write in an hour (docs/EXTENSIONS.md "Hooks").
const MAX_REACTION_WRITES: usize = 5_000;
const MAX_REACTION_GROWTH: usize = 4_000_000;
/// … and how often ask the model, which may cost the user money.
const MAX_REACTION_ASKS: usize = 30;
const REACTION_WRITES_TIME: Duration = Duration::from_secs(60 * 60);

/// Names each `brulion.ai` call of this run of the app: a late answer finds the call it belongs
/// to or none, never another session's.
static AI_CALL_SEQ: AtomicU64 = AtomicU64::new(1);
/// Monotonic id generator for `brulion.notify` deliveries (`brulion://extension-notify`).
static NOTIFY_SEQ: AtomicU64 = AtomicU64::new(1);

fn is_builtin_id(ext_id: &str) -> bool {
    builtin_extensions()
        .iter()
        .any(|b| b.extension.id == ext_id)
}

type EnabledMap = HashMap<String, bool>;
type ViewParamsCache = HashMap<(String, String), VariantMap>;
