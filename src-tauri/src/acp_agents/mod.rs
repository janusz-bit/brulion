//! Wave 12B: Real ACP Coding Agents (`brulion-acp`), Token Usage & API-Equivalent Cost Tracking
//! (`brulion-agentusage`), Subscription Rate Limits (`brulion-agentlimits`), Ephemeral Secret Drop
//! Cards (`brulion-secretdrop`), and Remote ACP Device Pairing / Tailscale Trust
//! (`brulion-tailscale`).
//!
//! Security and cross-platform invariants:
//! * Zero unsafe code (`#![forbid(unsafe_code)]`) and compiles cleanly with `-D warnings` on both
//!   `x86_64-unknown-linux-gnu` and `aarch64-linux-android`.
//! * Ephemeral Secret Drop files are created owner-only (`0o600` inside a `0o700` run folder on
//!   Unix) via [`brulion_secretdrop::SecretDrop`] with lifetimes bounded to
//!   [`brulion_secretdrop::MAX_LIFETIME_MS`], never persisted in `shell-state.json`, never logged
//!   or echoed in `Debug` output, and swept on expiry, session stop, or explicit discard.
//! * Paired remote ACP device bearer tokens live exclusively in `shell-state.json` (`0o600` on
//!   Unix) with redacted `Debug` output and masked DTOs (`hasToken: bool`).
//! * Because [`brulion_acp::Client`] uses a `!Send` line sink, every live ACP subprocess session
//!   owns its [`Client`] on a dedicated OS worker thread bridged by `std::sync::mpsc`.

#![forbid(unsafe_code)]

mod commands;
mod discovery;
mod dto;
mod plugin_hooks;
mod runtime;
mod secret_drop;
mod session;
mod session_worker;
mod share;
mod stderr;
mod tailscale;
#[cfg(test)]
mod tests;
mod usage_limits;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use brulion_host::Clock;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use self::session::AcpSessionHandle;

// Re-export Tauri commands via glob so `#[tauri::command]` macro-generated `__cmd__*` and
// `__tauri_command_name_*` items remain visible to `tauri::generate_handler!` in `lib.rs`.
pub use self::commands::*;
pub use self::dto::*;
pub use self::runtime::AcpAgentsRuntime;
pub use self::share::*;

pub(crate) use self::session::{
    AcpLiveSessionSnapshot, AcpPromptPicture, build_no_redirect_http_client,
};
pub(crate) use self::share::{export_shared_projects_file, refresh_shared_agents_later};
pub(crate) use self::tailscale::is_host_tailscale_probe_disabled;

/// Tauri event name emitted for live ACP session updates (`delta`, `toolApproval`, `status`,
/// `done`, `error`).
pub const ACP_EVENT: &str = "brulion://acp-event";

/// Maximum duration `acp_session_start` waits synchronously for the ACP `initialize` +
/// `session/new` handshake before returning `"starting"` and continuing asynchronously.
const STARTUP_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(4);

/// The `stopReason` of an `error` event whose message is offered back to its window.
const UNSENT_STOP_REASON: &str = "unsent";

/// How long a window has to take a message back; then its thread says why it was not sent.
const TAKE_BACK_LIMIT: Duration = Duration::from_secs(10);

/// How long the computer waits for the end of a turn before it says that it still runs.
const TURN_WAIT_SECONDS: i32 = 25;

/// How long a session that is stopped still tries to say so to a paired computer.
const REMOTE_FLUSH_LIMIT: Duration = Duration::from_secs(2);

/// Maximum buffered ACP events kept per session for `acp_session_poll`.
const MAX_BUFFERED_EVENTS: usize = 500;

/// Maximum buffered chat messages kept per ACP session.
const MAX_SESSION_MESSAGES: usize = 400;

/// Default lifetime for an ephemeral Secret Drop when the caller omits `lifetimeSeconds` (5 min).
const DEFAULT_SECRET_LIFETIME_SECONDS: u64 = 5 * 60;

/// Default lookback window in days for `agent_usage_summary`.
const DEFAULT_USAGE_DAYS: u32 = 30;

/// Maximum lookback window in days for `agent_usage_summary`.
const MAX_USAGE_DAYS: u32 = 400;

/// HTTP timeout in milliseconds for subscription rate-limit probes.
const LIMITS_HTTP_TIMEOUT_MS: i32 = 12_000;

/// Global monotonic counter for session, turn, permission, and drop IDs.
static ID_SEQ: AtomicU64 = AtomicU64::new(1);

/// Global monotonic revision counter bumped whenever any live chat/ACP thread state changes,
/// waking long-polling `GET /acp/v1/chats?since=...` clients immediately.
static CHAT_LIVE_REVISION: AtomicU64 = AtomicU64::new(1);

/// Returns the current live-chat revision counter.
pub fn chat_live_revision() -> u64 {
    CHAT_LIVE_REVISION.load(Ordering::SeqCst)
}

/// Increments and returns the live-chat revision counter.
pub fn bump_chat_live_revision() -> u64 {
    CHAT_LIVE_REVISION.fetch_add(1, Ordering::SeqCst) + 1
}

type SessionRegistry = Arc<Mutex<HashMap<String, Arc<AcpSessionHandle>>>>;
type StartupReply = mpsc::Sender<Result<(), String>>;

fn next_id(prefix: &str) -> String {
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let rand_tail = brulion_util::strings::random_text("0123456789abcdef", 8);
    format!("{prefix}_{seq}_{rand_tail}")
}

fn current_utc_ms() -> i64 {
    Timestamp::now().as_millisecond()
}

fn format_utc_iso(ms: i64) -> Option<String> {
    Timestamp::from_millisecond(ms)
        .ok()
        .map(|ts| ts.to_string())
}

fn i64_to_u64_clamped(v: i64) -> u64 {
    u64::try_from(v.max(0)).unwrap_or(0)
}

fn truncate_str(text: &str, max_chars: usize) -> String {
    let mut iter = text.chars();
    let collected: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

/// Host wall-clock and monotonic clock implementation for `brulion_acp::Client`.
struct HostClock {
    started: Instant,
}

impl HostClock {
    fn new() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl Clock for HostClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        let tz = TimeZone::system();
        tz.to_datetime(Timestamp::now())
    }

    fn now_utc_ms(&self) -> i64 {
        current_utc_ms()
    }

    fn monotonic_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}
