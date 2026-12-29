//! Cross-device live thread mirroring, steering, and remote project orchestration.
//!
//! Two halves live here:
//!
//! 1. **Desktop host side** (`host_chat_*`): called by `ipc_server.rs` when `brulion-cli acp serve`
//!    (authenticated via [`brulion_ipc::server::GrantScope::Share`]) or `brulion-cli app chat …`
//!    queries or steers the desktop app's live ACP coding sessions, streaming built-in AI turns,
//!    and saved conversations (`.brulion/chats/*.json`).
//! 2. **Phone / client side** (`acp_remote_*` Tauri commands): runs on both Android and Desktop
//!    using `tauri_plugin_http::reqwest` (no redirects, bounded reads, bearer auth) to list each
//!    paired computer's live threads, recent saved threads, Code mode projects, partners, branches,
//!    and git changes, read conversation transcripts, stream live updates via long-polling, send /
//!    queue / steer / stop / resume messages, answer pending approvals or questions, change agent
//!    options, and start new threads (Notes or Code project, local or new git worktree) on a remote
//!    computer — mirroring T3 Code's cross-device workflow.
//! 3. **A device that cannot serve** (a phone; `start_device_publisher`): publishes its own
//!    conversations to every host it is paired with (`POST devices/publish`), takes what other
//!    devices ask of it from its inbox there (`GET devices/inbox?wait=`, a long poll), runs it with
//!    the `host_chat_*` handlers as if its own user had asked, and says so (`POST devices/done`).
//!    A client lists such devices through their host (`GET devices`, `chats…?device=<id>`): a
//!    device id `<host>~<device>` names one, `self~<device>` one that publishes through this app's
//!    own `acp serve`.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        test,
        feature = "e2e"
    )),
    allow(dead_code)
)]

use std::time::Duration;

use brulion_acp::appchats::MAX_REMOTE_PAGE_BYTES;

mod cache;
mod client;
mod client_http;
mod dto;
mod host_chat;
mod host_format;
mod host_start_send;
mod links;
mod orchestrator;
mod orchestrator_workspace;
mod paths;
mod publisher;
mod terminal;

#[cfg(test)]
mod tests;

pub const EVENT_REMOTE_TERMINAL_OUTPUT: &str = "brulion://remote-terminal-output";

const ACP_PATH_PREFIX: &str = "AI/acp--";
const THREAD_PATH_PREFIX: &str = "AI/thread--";
const REMOTE_HTTP_MAX_BODY_BYTES: usize = MAX_REMOTE_PAGE_BYTES + 256 * 1024;
const DEFAULT_OVERVIEW_TIMEOUT_SECS: u64 = 6;
const DEFAULT_ACTION_TIMEOUT_SECS: u64 = 30;
/// A message with pictures (megabytes, over a phone's connection) is given this long.
const PICTURES_ACTION_TIMEOUT_SECS: u64 = 120;
/// The code of a refusal of a message's pictures (`chats/send`'s `bad_pictures`): what a remote
/// command's error starts with, so the interface says it in the user's language.
const BAD_PICTURES: &str = "bad_pictures";
const MAX_LONG_POLL_SECS: u32 = 20;
/// How often a conversation with an AI agent is looked at for messages its thread lacks.
const ACP_THREAD_MIRROR_POLL: Duration = Duration::from_millis(200);
/// How much longer to wait before trying again to write what could not be written
/// ([`links::AcpMirror::Pending`]): another notebook may stay open, or the app locked, for hours.
const ACP_THREAD_MIRROR_RETRY: Duration = Duration::from_secs(1);
/// The conversations with AI agents whose threads are remembered (the oldest forgotten first).
const MAX_ACP_THREAD_LINKS: usize = 256;
/// Persistent offline remote-threads cache bounds.
const REMOTE_CACHE_VERSION: u32 = 1;
const REMOTE_CACHE_MAX_HOSTS: usize = 50;
const REMOTE_CACHE_MAX_CHATS_PER_HOST: usize = 50;
const REMOTE_CACHE_MAX_TRANSCRIPT_BYTES: usize = 256 * 1024;

// Public & crate-internal API re-exports (preserves exact `crate::remote_threads::*` contract).
pub(crate) use cache::purge_remote_threads_cache_for_device;
pub use client::*;
pub use dto::{
    AcpThreadNotesAccessDto, AcpThreadSendResultDto, AcpThreadSessionDto, RemoteActionResultDto,
    RemoteBranchDto, RemoteBranchesResultDto, RemoteChatPartnerDto, RemoteFileChangeDto,
    RemoteHostStateDto, RemoteOverviewDto, RemotePictureDto, RemotePictureInput,
    RemoteProjectChangesDto, RemoteProjectDto, RemoteStartResultDto, RemoteThreadDetailDto,
    RemoteThreadMessageDto, RemoteThreadOptionChoiceDto, RemoteThreadOptionDto,
    RemoteThreadPictureDto, RemoteThreadQuestionDto, RemoteThreadSnapshotDto, RemoteThreadStepDto,
    RemoteThreadSummaryDto, RemoteThreadToolDto,
};
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) use host_chat::{
    host_chat_answer, host_chat_delete, host_chat_list, host_chat_live, host_chat_option,
    host_chat_partners, host_chat_read, host_chat_rename, host_chat_resume, host_chat_stop,
    host_chat_wait_outcome,
};
pub(crate) use host_start_send::notebook_file_uri;
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(crate) use host_start_send::{host_chat_send, host_chat_start};
#[cfg(test)]
pub(crate) use links::register_test_acp_link;
pub(crate) use links::{
    handoff_before_prompt, keep_ended_acp_session, resume_acp_queue,
    stop_acp_sessions_for_deleted_thread, take_message_out, tell_why_unsent, write_owed_on_exit,
};
pub use orchestrator::*;
pub use paths::{acp_session_path, saved_thread_path};
pub use publisher::*;
pub use terminal::*;
