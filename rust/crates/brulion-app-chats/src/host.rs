//! Narrow host traits lent by the application shell (Tauri v2, WASM, CLI, or tests).
//!
//! No Qt, no direct filesystem/network/process I/O, no ambient system clock (R7). Every
//! side effect passes through one of the traits below so controllers stay deterministic,
//! single-threaded state machines.

use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::{AppAnswer, DeviceKind, McpServer};
use brulion_ai::{Request as AiRequest, Settings as AiSettings};
use brulion_chat::HistoryMessage;
use brulion_dates::Now;
use brulion_host::{Clock, Http};
use brulion_qtjson::{Object, Value};
use jiff::civil::Date;

/// A partner a conversation can talk to: the built-in assistant (`""`), an ACP agent
/// (`"acp:<id>"`), or an extension partner.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PartnerInfo {
    /// Partner id: `""` for built-in AI, `"acp:<id>"` for an ACP agent, or an extension id.
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// Optional short subtitle (e.g. model name or host name).
    pub subtitle: String,
    /// Whether this partner is an ACP agent.
    pub is_agent: bool,
    /// Whether this partner runs on another computer over HTTP.
    pub is_remote: bool,
    /// Whether this partner is ready to accept turns.
    pub available: bool,
}

/// Lightweight page metadata returned by [`NotebookHost::pages`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageSummary {
    /// Vault-relative path (e.g. `"Dom.md"`, `"AI/2026-11-15 Plan.md"`).
    pub path: String,
    /// Display title without folder or `.md` extension.
    pub title: String,
    /// Whether the note is encrypted (`.md.age` / encrypted frontmatter).
    pub encrypted: bool,
}

/// A Code mode project known to the host.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProjectInfo {
    /// Project id (slug, e.g. `"sklep"`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Absolute path of the project's folder on this machine (`""` for remote-only projects).
    pub folder: String,
    /// Default agent partner for threads of this project (`""` none).
    pub partner: String,
    /// Whether this project lives on a remote host.
    pub remote: bool,
    /// Remote host id / agent id when [`Self::remote`] is true.
    pub host_id: String,
}

/// Result of creating a worktree for a Code thread.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorktreeCreated {
    /// Absolute path of the created worktree folder.
    pub folder: String,
    /// Git branch name created for the worktree.
    pub branch: String,
}

/// Output snapshot of a host-managed terminal (`terminal/output`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TerminalOutput {
    /// Captured UTF-8 output (already truncated to the terminal's output byte limit).
    pub output: String,
    /// Whether older output was truncated to fit the byte limit.
    pub truncated: bool,
    /// Exit status once the command has exited (`None` while running).
    pub exit_code: Option<i32>,
    /// Signal name if terminated by a signal (`None` otherwise).
    pub signal: Option<String>,
}

/// An OS/UI notification raised by a chat controller or an agent (`chatNotify`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatNotification {
    /// Conversation path that originated the notification (`""` if global).
    pub path: String,
    /// Short title.
    pub title: String,
    /// Body text.
    pub body: String,
    /// Kind: `"answered"`, `"asking"`, `"failed"`, `"agent"`, `"secret"`.
    pub kind: String,
}

/// Notebook files, time, language, and per-notebook device-local key-value store.
pub trait NotebookHost {
    /// Absolute path to the notebook root folder (`""` when running without a local folder).
    fn root(&self) -> &str;
    /// Notebook / UI language code (`"pl"`, `"en"`, `"de"`, …).
    fn language(&self) -> &str;
    /// Whether a vault-relative file exists.
    fn exists(&self, path: &str) -> bool;
    /// Reads a UTF-8 vault note; `None` if missing or unreadable.
    fn read(&self, path: &str) -> Option<String>;
    /// Overwrites an existing vault note (or creates it if missing).
    fn write(&mut self, path: &str, content: &str) -> Result<(), String>;
    /// Creates a new vault note (parent folders created automatically).
    fn create(&mut self, path: &str, content: &str) -> Result<(), String>;
    /// Renames a vault note and updates links if the host supports it.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), String>;
    /// Removes a vault note.
    fn remove(&mut self, path: &str) -> Result<(), String>;
    /// Lists all vault-relative file paths.
    fn files(&self) -> Vec<String>;
    /// Lists pages (Markdown notes) for `@` mentions and search.
    fn pages(&self) -> Vec<PageSummary>;
    /// Last modification timestamp of a vault file in UTC milliseconds, if known.
    fn modified_utc_ms(&self, path: &str) -> Option<i64>;
    /// Reads raw bytes of a vault attachment (e.g. a picture).
    fn read_binary(&self, path: &str) -> Option<Vec<u8>>;
    /// Writes raw bytes of a vault attachment (creating parent folders as needed).
    fn write_binary(&mut self, path: &str, bytes: &[u8]) -> Result<(), String>;
    /// Appends a line to the journal page for `date` (e.g. `- 🤖 [[AI/...]]`).
    fn append_journal_entry(&mut self, date: Date, line: &str) -> Result<(), String>;
    /// Current local wall-clock time and zone.
    fn now(&self) -> Now;
    /// Current UTC timestamp in milliseconds since the Unix epoch.
    fn now_utc_ms(&self) -> i64;
    /// Current monotonic clock reading in milliseconds.
    fn monotonic_ms(&self) -> u64;
    /// Reads a device-local (unsynced) value for this notebook.
    fn local_get(&self, key: &str) -> Option<Value>;
    /// Writes a device-local (unsynced) value for this notebook.
    fn local_set(&mut self, key: &str, value: Value);
    /// Removes a device-local key for this notebook.
    fn local_remove(&mut self, key: &str);
}

/// Built-in AI model backend (`brulion-ai` streaming/non-streaming completions).
pub trait AiCompletionHost {
    /// Current AI settings.
    fn ai_settings(&self) -> AiSettings;
    /// Whether the built-in AI is configured and ready to answer.
    fn ai_usable(&self) -> bool {
        self.ai_settings().usable()
    }
    /// Whether the built-in AI runs on the local device (`provider == "local"`).
    fn ai_is_local(&self) -> bool {
        self.ai_settings().provider == "local"
    }
    /// Human-readable model description (used in reports and UI subtitles).
    fn ai_model_description(&self) -> String {
        let s = self.ai_settings();
        brulion_aireport::model_description(&s.provider, &s.model)
    }
    /// Display name of the built-in AI assistant partner.
    fn ai_partner_name(&self) -> String {
        "AI assistant".to_owned()
    }
    /// Starts an AI request (for a chat turn or title regeneration). Returns a request id.
    fn ai_send(&mut self, request: AiRequest) -> Result<u64, String>;
    /// Cancels an in-flight AI request.
    fn ai_cancel(&mut self, handle: u64);
}

/// Extension-provided chat partners.
pub trait ExtensionHost {
    /// Lists extension-backed chat partners.
    fn extension_partners(&self) -> Vec<PartnerInfo>;
    /// Starts a turn with an extension partner. Returns a request id.
    fn extension_run(
        &mut self,
        partner: &str,
        conversation: &str,
        prompt: &str,
        history: &[HistoryMessage],
        pictures: &[String],
    ) -> Result<u64, String>;
    /// Answers a pending question from an extension partner.
    fn extension_answer(&mut self, conversation: &str, option: &str) -> bool;
    /// Stops a running extension turn.
    fn extension_stop(&mut self, conversation: &str);
}

/// Code mode projects, worktrees, scratch folders, and git checkpoints.
pub trait CodeProjectHost {
    /// Looks up a project by id.
    fn project(&self, id: &str) -> Option<ProjectInfo>;
    /// Lists all configured Code projects.
    fn projects(&self) -> Vec<ProjectInfo>;
    /// Ensures a scratch folder exists for a projectless Code thread and returns its path.
    fn scratch_folder(&mut self, thread: &str) -> Option<String>;
    /// Creates a new worktree for `project_id` with a branch derived from `title`.
    fn create_worktree(&mut self, project_id: &str, title: &str)
    -> Result<WorktreeCreated, String>;
    /// Takes a git checkpoint snapshot in `folder` and returns its checkpoint id.
    fn take_checkpoint(&mut self, folder: &str, message: &str) -> Result<String, String>;
    /// Restores a previously recorded git checkpoint in `folder`.
    fn restore_checkpoint(&mut self, folder: &str, checkpoint_id: &str) -> Result<(), String>;
    /// Whether `folder` is inside a git repository.
    fn is_git_repo(&self, folder: &str) -> bool;
}

/// Local agent processes, terminals, sandboxed disk access, HTTP transport, and app-control tunnel.
pub trait AgentHost {
    /// Spawns a local ACP agent stdio process and returns a process id.
    fn spawn_agent(
        &mut self,
        program: &str,
        args: &[String],
        cwd: &str,
        env: &[(String, String)],
    ) -> Result<u64, String>;
    /// Writes bytes (JSON-RPC lines) to a running agent process's stdin.
    fn write_agent(&mut self, process: u64, bytes: &[u8]);
    /// Terminates a running agent process.
    fn kill_agent(&mut self, process: u64);
    /// Reads a UTF-8 file on disk (outside or inside the notebook; caller enforces boundary).
    fn read_disk_file(&self, abs_path: &str) -> Result<String, String>;
    /// Writes a UTF-8 file on disk (creating parent directories as needed).
    fn write_disk_file(&mut self, abs_path: &str, content: &str) -> Result<(), String>;
    /// Checks whether a file exists on disk.
    fn disk_file_exists(&self, abs_path: &str) -> bool;
    /// Removes a file on disk (used when undoing newly created files).
    fn remove_disk_file(&mut self, abs_path: &str) -> Result<(), String>;
    /// Creates a host-managed terminal for an agent (`terminal/create`) and returns its id.
    fn terminal_create(
        &mut self,
        command: &str,
        args: &[String],
        cwd: &str,
        env: &[(String, String)],
        output_byte_limit: i64,
    ) -> Result<String, String>;
    /// Reads the current output and exit state of a terminal (`terminal/output`).
    fn terminal_output(&self, id: &str) -> Option<TerminalOutput>;
    /// Kills a running terminal (`terminal/kill`).
    fn terminal_kill(&mut self, id: &str) -> bool;
    /// Releases a terminal and frees its resources (`terminal/release`).
    fn terminal_release(&mut self, id: &str);
    /// Optional HTTP client for remote agents (`RemoteStream`, pairing, check, recovery).
    fn http(&self) -> Option<Rc<dyn Http>>;
    /// Shared clock handle for `brulion-acp` clients and remote streams.
    fn clock(&self) -> Arc<dyn Clock>;
    /// Optional Brulion MCP server descriptor passed to local ACP sessions.
    fn mcp_server_command(&self, conversation: &str, app_control: bool) -> Option<McpServer>;
    /// Device kind of this app instance (desktop, phone, browser).
    fn device_kind(&self) -> DeviceKind;
    /// Whether this device can spawn local agent processes (true on desktop, false on mobile/WASM).
    fn supports_local_agents(&self) -> bool {
        self.device_kind() == DeviceKind::Computer
    }
    /// Whether app-control live tools are enabled for remote/local agents.
    fn app_control_enabled(&self) -> bool;
    /// Dispatches a tunneled `_brulion/app` call to the app's remote-control surface.
    fn app_control_call(
        &mut self,
        scope: &str,
        method: &str,
        params: &Object,
        conversation: &str,
    ) -> AppAnswer;
}

/// Sink for user-visible notifications.
pub trait NotificationHost {
    /// Delivers a notification (OS notification, badge, toast).
    fn notify(&mut self, notification: ChatNotification);
}

/// Complete host interface for [`crate::chats::WorkspaceChats`] and [`crate::control::ChatControl`].
pub trait ChatHost:
    NotebookHost + AiCompletionHost + ExtensionHost + CodeProjectHost + AgentHost + NotificationHost
{
}

impl<T> ChatHost for T where
    T: NotebookHost
        + AiCompletionHost
        + ExtensionHost
        + CodeProjectHost
        + AgentHost
        + NotificationHost
{
}
