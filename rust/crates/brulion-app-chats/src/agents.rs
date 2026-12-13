//! External ACP AI agents (local stdio and remote HTTP-relayed) (`src/app/shell/workspaceagents.{h,cpp}`).
//!
//! Manages configured agents (`acp:<id>`), local stdio processes (via [`AgentHost`]) and remote
//! HTTP streams (`brulion_acp::RemoteStream`), session persistence and option caching, tool-call
//! and plan tracking, permission prompts with auto-approvals (`"ask"` / `"edits"` / `"all"`),
//! file snapshots and per-turn undo, `fs/*` and `terminal/*` host handlers, `_brulion/app` live
//! tool tunneling, sign-in flows, remote pairing/checking/recovery, and Code-mode thread binding.
//!
//! Pure single-threaded state machine: no Qt, no direct OS I/O, no ambient clock. Events are
//! drained via [`WorkspaceAgents::take_events`], and timers are driven via [`WorkspaceAgents::tick`].

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use brulion_acp::{
    APP_FEATURE, APP_META_KEY, APP_METHOD, APP_SCOPE_CHAT, APP_SCOPE_CONTROL, AppAnswer, AppCall,
    AppSession, AuthMethod, Block, CODE_FEATURE, CODE_META_KEY, Capabilities, Choice, Client,
    ClientEvent, CodeSession, Command, ConfigOption, DeviceKind, Diff, End, Failure, FailureKind,
    INVALID_PARAMS, MAX_DIFF_CHARS, MAX_TOOL_OUTPUT_CHARS, METHOD_NOT_FOUND, Permission, PlanEntry,
    REMOTE_WAIT_SECONDS, RESOURCE_NOT_FOUND, RemoteError, RemoteErrorKind, RemoteStream,
    RemoteTurn, RemoteTurnState, SCRATCH_FEATURE, SCRATCH_PROJECT, StreamEvent, ToolCall,
    TurnInput, Usage, answer_remote_question, cancel_remote_turn, describe_input, device_kind_from,
    fetch_remote_info, fetch_remote_turn, keep_last as acp_keep_last, model_name, model_rows,
    normalize_remote_base, pair_remote, read_checkpoint, read_permission, text_lines,
};
use brulion_chat::HistoryMessage;
use brulion_codefiles::{mentioned_paths, relative_inside};
use brulion_qt::{clean_path, dir_file_path, eq_ignoring_case, number_f};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_util::paths::{basename, normalize as normalize_vault_path, strip_markdown_extension};
use brulion_util::strings::{random_text, utf16_len};
use brulion_util::unicode::to_lower;

use crate::host::{AgentHost, ChatHost, NotebookHost, PartnerInfo};
use crate::tools::{ToolStep, ended_tools, tools_answer};

/// Partner id prefix for ACP agents (`"acp:claude"`, `"acp:codex"`, …).
pub const AGENT_PREFIX: &str = "acp:";
/// Internal session key used by [`WorkspaceAgents::check`].
const CHECK_KEY: &str = "\x01check";
/// Local-store keys.
const SESSIONS_KEY: &str = "chat.agentSessions";
const OPTIONS_KEY: &str = "chat.agentOptions";
const APPROVALS_KEY: &str = "chat.agentApprovals";
const REMOTE_TURNS_KEY: &str = "chat.remoteTurns";
/// Maximum files snapshotted per turn for undo.
pub const MAX_TURN_CHANGES: usize = 200;
/// Maximum file size (bytes) snapshotted for undo.
pub const MAX_TURN_CHANGE_BYTES: usize = 1024 * 1024;
/// Maximum `@file` links attached to a Code-mode prompt.
const MAX_CODE_MENTIONS: usize = 10;

/// Configuration of one ACP agent (local command or remote `brulion-cli acp serve` host).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentConfig {
    /// Short stable identifier (e.g. `"claude"`, `"codex"`).
    pub id: String,
    /// Human-readable display name (e.g. `"Claude Code"`).
    pub name: String,
    /// Command line for a local stdio agent (empty for remote agents).
    pub command: String,
    /// Remote host base URL (`https://...`), empty for local agents.
    pub url: String,
    /// Remote host bearer token.
    pub token: String,
    /// Remote host display name (e.g. `"raspberry-pi-4"`).
    pub host: String,
    /// Agent id offered by the remote host (e.g. `"claude"`).
    pub remote_agent: String,
    /// Remote host's notebook root folder (for `file://` URIs).
    pub root: String,
    /// Whether this agent may use Brulion's live `brulion_app_*` tools.
    pub app_control: bool,
    /// Whether this agent is enabled in partner pickers.
    pub enabled: bool,
}

impl AgentConfig {
    /// Creates a local agent configuration (enabled by default).
    pub fn local(
        id: impl Into<String>,
        name: impl Into<String>,
        command: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            command: command.into(),
            enabled: true,
            ..Self::default()
        }
    }

    /// Creates a remote agent configuration (enabled by default).
    pub fn remote(
        id: impl Into<String>,
        name: impl Into<String>,
        url: impl Into<String>,
        token: impl Into<String>,
        host: impl Into<String>,
        remote_agent: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            url: url.into(),
            token: token.into(),
            host: host.into(),
            remote_agent: remote_agent.into(),
            enabled: true,
            ..Self::default()
        }
    }

    /// Whether this agent runs on another computer over HTTP.
    pub fn is_remote(&self) -> bool {
        !self.url.trim().is_empty()
    }

    /// Partner id (`"acp:<id>"`).
    pub fn partner_id(&self) -> String {
        format!("{AGENT_PREFIX}{}", self.id)
    }

    /// Display label (`"Claude Code"` or `"Claude Code on raspberry-pi-4"`).
    pub fn display_label(&self) -> String {
        let base = if self.name.trim().is_empty() {
            if self.id.is_empty() {
                tr!("brulion::shell::WorkspaceAgents", "AI agent")
            } else {
                self.id.clone()
            }
        } else {
            self.name.trim().to_owned()
        };
        if self.is_remote() && !self.host.trim().is_empty() {
            tr!(
                "brulion::shell::WorkspaceAgents",
                "%1 on %2",
                disambiguation = "an AI agent on its computer: “Claude Code on raspberry-pi-4”",
                base,
                self.host.trim()
            )
        } else {
            base
        }
    }
}

/// UI row for an agent's session config option (`agentOptionRow` in C++).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentOptionRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub boolean: bool,
    pub current: String,
    pub current_name: String,
    pub choices: Vec<Choice>,
    /// True when a 2-choice select represents an On/Off toggle (e.g. Fast mode).
    pub on_off: bool,
    pub on_value: String,
    pub off_value: String,
    pub is_on: bool,
}

/// Code-mode target for a thread (project, worktree/branch, or scratch folder).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodePlace {
    pub project: String,
    pub project_name: String,
    pub folder: String,
    pub branch: String,
    pub worktree: String,
    pub thread: String,
    pub pull_request: String,
    pub remote: bool,
    pub url: String,
    pub host_name: String,
}

impl CodePlace {
    pub fn is_empty(&self) -> bool {
        self.project.is_empty()
    }

    pub fn is_scratch(&self) -> bool {
        self.project == SCRATCH_PROJECT
    }

    /// Converts to ACP's [`CodeSession`] metadata sent to a remote host.
    pub fn to_code_session(&self) -> CodeSession {
        CodeSession {
            project: self.project.clone(),
            worktree: self.worktree.clone(),
            branch: self.branch.clone(),
            thread: if self.is_scratch() {
                self.thread.clone()
            } else {
                String::new()
            },
        }
    }
}

/// A file modified during an agent turn, with its before-snapshot for undo.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileChange {
    /// Vault-relative path (or absolute path for Code mode).
    pub path: String,
    /// Whether the file existed before the turn modified it.
    pub existed_before: bool,
    /// Content before the turn (when `known` is true).
    pub before: String,
    /// Whether `before` is definitely known (false if a diff was ambiguous or truncated).
    pub known: bool,
    /// Whether the change is a notebook note (vs. disk file in Code mode).
    pub is_note: bool,
}

/// Result of undoing a turn's file changes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UndoReport {
    pub restored: usize,
    pub deleted: usize,
    pub skipped: usize,
    pub paths: Vec<String>,
}

/// Pending question shown to the user for a conversation (permission or sign-in).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentQuestion {
    pub title: String,
    pub details: String,
    pub options: Vec<String>,
    pub option_ids: Vec<String>,
    pub diffs: Vec<Diff>,
    pub plan: String,
    pub kind: String,
    pub input_action: String,
    pub input_description: String,
    pub input_command: String,
    pub input_fields: Vec<(String, String)>,
    pub sign_in: bool,
    /// When set, this question came from a recovered remote turn on `remote_turn_id`.
    pub remote_turn_id: String,
    pub remote_question_id: String,
}

impl AgentQuestion {
    pub fn is_empty(&self) -> bool {
        self.options.is_empty() && self.title.is_empty()
    }
}

/// Remote turn saved to device-local storage for recovery after an app restart.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteTurnRecord {
    pub path: String,
    pub agent_id: String,
    pub turn_id: String,
    pub host_name: String,
}

/// Summary of work currently in flight on a remote computer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteWork {
    pub path: String,
    pub agent_name: String,
    pub host_name: String,
    pub status: String,
}

/// Target info for opening a remote terminal attached to a Code thread.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteTerminalTarget {
    pub url: String,
    pub token: String,
    pub host_name: String,
    pub session: CodeSession,
}

/// Events emitted by [`WorkspaceAgents`] (replacing Qt signals).
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    Progress {
        path: String,
        text: String,
        thoughts: String,
    },
    Status {
        path: String,
        text: String,
    },
    ActivityChanged {
        path: String,
    },
    SessionChanged {
        path: String,
    },
    QuestionChanged {
        path: String,
    },
    AutoAnswered {
        path: String,
        summary: String,
    },
    Finished {
        path: String,
        text: String,
        stop_reason: String,
    },
    Failed {
        path: String,
        error: String,
    },
    OwnTurnStarted {
        path: String,
    },
    BackgroundChanged {
        path: String,
        count: usize,
    },
    CheckpointRecorded {
        path: String,
        turn_id: String,
        checkpoint_id: String,
        at: String,
    },
    ChangesChanged {
        path: String,
    },
    ApprovalsChanged,
    PartnersChanged,
    Checked {
        agent_id: String,
        ok: bool,
        message: String,
    },
    Paired {
        ok: bool,
        message: String,
        agents: Vec<AgentConfig>,
    },
    RemoteTurnsChanged,
    NotesChanged {
        paths: Vec<String>,
    },
}

// ---- pure helpers -------------------------------------------------------------------------------

/// Whether `partner` names an ACP agent (`"acp:..."`).
pub fn is_agent(partner: &str) -> bool {
    partner.starts_with(AGENT_PREFIX) && partner.len() > AGENT_PREFIX.len()
}

/// Extracts `<id>` from `"acp:<id>"` (or returns `""` if not an agent partner).
pub fn agent_id(partner: &str) -> &str {
    partner.strip_prefix(AGENT_PREFIX).unwrap_or("")
}

/// Built-in preset configurations for popular ACP agents.
pub fn presets() -> Vec<AgentConfig> {
    vec![
        AgentConfig::local("antigravity", "Antigravity", "agy acp"),
        AgentConfig::local(
            "claude",
            "Claude Code",
            "npx -y @agentclientprotocol/claude-agent-acp",
        ),
        AgentConfig::local("codex", "Codex", "npx -y @agentclientprotocol/codex-acp"),
        AgentConfig::local("gemini", "Gemini CLI", "npx -y @google/gemini-cli --acp"),
        AgentConfig::local("opencode", "OpenCode", "npx -y opencode-ai acp"),
    ]
}

/// Splits a shell-style command line respecting single quotes, double quotes, and backslash escapes.
pub fn split_command(command: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut has_token = false;

    for c in command.chars() {
        if escaped {
            current.push(c);
            escaped = false;
            has_token = true;
            continue;
        }
        if c == '\\' && !in_single {
            escaped = true;
            has_token = true;
            continue;
        }
        if c == '\'' && !in_double {
            in_single = !in_single;
            has_token = true;
            continue;
        }
        if c == '"' && !in_single {
            in_double = !in_double;
            has_token = true;
            continue;
        }
        if c.is_whitespace() && !in_single && !in_double {
            if has_token {
                args.push(std::mem::take(&mut current));
                has_token = false;
            }
            continue;
        }
        current.push(c);
        has_token = true;
    }
    if escaped {
        current.push('\\');
    }
    if has_token {
        args.push(current);
    }
    args
}

/// Resolves a command line string into `[program, args...]`, wrapping `.cmd`/`.bat` through
/// `cmd.exe /c` on Windows when `on_windows` is true and `find` resolves the executable.
pub fn command_line(
    command: &str,
    on_windows: bool,
    mut find: impl FnMut(&str) -> String,
) -> Vec<String> {
    let mut parts = split_command(command);
    if parts.is_empty() {
        return parts;
    }
    let found = find(&parts[0]);
    if !found.is_empty() {
        parts[0] = found;
    }
    if on_windows {
        let lower = parts[0].to_ascii_lowercase();
        if lower.ends_with(".cmd") || lower.ends_with(".bat") {
            let mut wrapped = vec!["cmd.exe".to_owned(), "/c".to_owned()];
            wrapped.extend(parts);
            return wrapped;
        }
    }
    parts
}

/// Builds the system/context preamble sent on the first turn of a notebook conversation.
pub fn context(
    root: &str,
    conversation: &str,
    page: &str,
    tools: bool,
    app: bool,
    chat: bool,
    device: &str,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "You are answering in the AI chat of Brulion, the user's notes app. Their notebook is the folder {root}: \
         Markdown notes linked with [[wiki links]], daily notes, tasks (\"- [ ]\" lines) and reminders."
    ));
    if tools {
        lines.push(
            "The MCP server \"brulion\" has tools for this notebook (search, queries, tasks, journals, pages): \
             use them to find and change notes rather than reading every file."
                .to_owned(),
        );
    }
    if tools && app && !device.is_empty() {
        lines.push(format!(
            "Its brulion_app_* tools also let you see and change the Brulion app on the user's device \"{device}\" \
             (where they talk with you, not the computer you run on) live while you work, over the network: \
             evaluate Luau (brulion_app_eval), load extensions for this run (brulion_app_load), set theme \
             tokens (brulion_app_theme) and settings (brulion_app_set), read and change the window's items \
             (brulion_app_inspect, brulion_app_set_property) — the app shows the user each change and they \
             can undo all of them."
        ));
    }
    if tools && app && device.is_empty() {
        lines.push(
            "Its brulion_app_* tools also let you see and change the running Brulion app live while you work: \
             evaluate Luau (brulion_app_eval), load extensions for this run (brulion_app_load), set theme \
             tokens (brulion_app_theme) and settings (brulion_app_set), read and change the window's items \
             (brulion_app_inspect, brulion_app_set_property) — the app shows the user each change and they \
             can undo all of them."
                .to_owned(),
        );
    }
    if tools && chat {
        lines.push(
            "Its brulion_app_chat_* tools reach the app's other AI partners (brulion_app_chat_partners: other \
             agents, the assistant): brulion_app_chat_start gives one a task as a sub-conversation of this one \
             and brulion_app_chat_wait returns its answer — for a second opinion or a subtask. With wake true \
             you need not wait: end your turn, and its end comes back as a message of this conversation that \
             starts with \"↩\" (from the app, not the user). When you need a token, a password, a PIN or a key \
             only the user can give, ask with brulion_app_chat_request_secret (a private card in the app) — \
             never in the chat, where it would be kept in the conversation's note. When the user asks to be \
             told of something (\"let me know when it is done\"), brulion_app_chat_notify shows them a \
             notification on their device; a click opens this conversation."
                .to_owned(),
        );
    }
    lines.push(format!(
        "This conversation is kept in the note \"{conversation}\" and the app writes your answers into it: never change \
         that note yourself."
    ));
    if !page.is_empty() {
        lines.push(format!(
            "The conversation is about the note \"{page}\" (attached)."
        ));
    }
    lines.push("Answer in Markdown, in the language of the user's message.".to_owned());
    lines.push(
        "The chat draws ```mermaid diagrams (flowchart, sequenceDiagram, pie), a ```chart block under a \
         Markdown table (lines \"type: bar\" — or line, pie — and \"title: …\") and $$…$$ formulas: use \
         them when a picture says it better."
            .to_owned(),
    );
    lines.join("\n")
}

/// Builds the system/context preamble sent on the first turn of a Code-mode thread.
pub fn code_context(
    name: &str,
    folder: &str,
    branch: &str,
    app: bool,
    chat: bool,
    pull_request: &str,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "You are working on the software project \"{name}\" in the folder {folder}, for the user of Brulion's Code \
         mode (a desktop app for coding agents, like T3 Code)."
    ));
    if !branch.is_empty() {
        lines.push(format!(
            "That folder is a git worktree of its own on the branch \"{branch}\": commit there; the user merges it or \
             opens a pull request from the app."
        ));
    }
    if !pull_request.is_empty() {
        lines.push(format!(
            "The branch checked out there is that of the pull request {pull_request}: the user wants you to work on it (review \
             it, fix it, finish it); its commits go to that pull request when pushed."
        ));
    }
    lines.push(
        "The user sees the project's changes as a git diff after each of your turns and can revert a turn, \
         commit, push and open a pull request in the app."
            .to_owned(),
    );
    if app {
        lines.push(
            "Its brulion_app_* tools let you see and change the running Brulion app live; change only what \
             the user asks for."
                .to_owned(),
        );
    }
    if chat {
        lines.push(
            "Its brulion_app_chat_* tools reach the app's other AI partners: brulion_app_chat_start gives one a \
             task as a sub-conversation of this thread (a second opinion, a review) and brulion_app_chat_wait \
             returns its answer (with wake true, end your turn instead: its end comes back as a message starting \
             with \"↩\"). A token, a password or a key only the user can give: brulion_app_chat_request_secret \
             (a private card in the app) — never in the chat. When the user asks to be told of something (\"let \
             me know when the tests pass\"), brulion_app_chat_notify shows them a notification on their device; \
             a click opens this thread."
                .to_owned(),
        );
    }
    lines.push(
        "Answer in Markdown, in the language of the user's message; keep the chat short and put the work into \
         the project."
            .to_owned(),
    );
    lines.join("\n")
}

/// Formats earlier turns of `history` (all except the last message) as a readable transcript
/// sent on a fresh ACP session that cannot resume an earlier session.
pub fn transcript(history: &[HistoryMessage]) -> String {
    if history.len() <= 1 {
        return String::new();
    }
    let mut parts = Vec::new();
    for m in &history[..history.len() - 1] {
        let content = m.content.trim();
        if content.is_empty() {
            continue;
        }
        let prefix = if m.role == "assistant" {
            "🤖 "
        } else {
            "🧑 "
        };
        parts.push(format!("{prefix}{content}"));
    }
    if parts.is_empty() {
        return String::new();
    }
    format!(
        "The conversation so far (🧑 the user's messages, 🤖 your answers):\n\n{}",
        parts.join("\n\n")
    )
}

/// Slices `text` from 1-based `line` for at most `limit` lines (`fs/read_text_file`).
pub fn lines(text: &str, line: i32, limit: i32) -> String {
    text_lines(text, line, limit)
}

/// Keeps the last `limit` bytes of `output`, respecting UTF-8 boundaries (`terminal/output`).
pub fn keep_last(output: &[u8], limit: i64) -> (Vec<u8>, bool) {
    acp_keep_last(output, limit)
}

/// Formats session context usage and cost (`"42 % of the context · 0.12 USD"`).
pub fn usage_text(usage: &Usage) -> String {
    let mut parts = Vec::new();
    if usage.size > 0 && usage.used > 0 {
        let percent = 100.0 * (usage.used as f64) / (usage.size as f64);
        let formatted = number_f(percent, if percent < 10.0 { 1 } else { 0 });
        parts.push(tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 % of the context",
            formatted
        ));
    }
    if usage.cost >= 0.0 {
        let mut cost = number_f(usage.cost, 2);
        if !usage.currency.is_empty() {
            cost.push(' ');
            cost.push_str(&usage.currency);
        }
        parts.push(cost);
    }
    parts.join(" · ")
}

/// Strips a single outer Markdown code fence (` ```lang\n...\n``` `) around a tool's output.
pub fn plain_output(text: &str) -> String {
    let t = text.trim();
    if !t.starts_with("```") || !t.ends_with("```") || t.len() < 6 {
        return text.to_owned();
    }
    let Some(first_end) = t.find('\n') else {
        return text.to_owned();
    };
    let Some(last_start) = t.rfind('\n') else {
        return text.to_owned();
    };
    if last_start <= first_end || t[last_start + 1..].trim() != "```" {
        return text.to_owned();
    }
    let inner = &t[first_end + 1..last_start];
    if inner.contains("\n```") || inner.starts_with("```") {
        text.to_owned()
    } else {
        inner.to_owned()
    }
}

/// Converts an ACP [`ConfigOption`] into a UI [`AgentOptionRow`], detecting 2-choice On/Off toggles.
pub fn agent_option_row(o: &ConfigOption) -> AgentOptionRow {
    let current = if o.boolean {
        if o.current.to_bool() { "true" } else { "false" }.to_owned()
    } else {
        o.current.to_qstring()
    };
    let mut row = AgentOptionRow {
        id: o.id.clone(),
        name: o.name.clone(),
        description: o.description.clone(),
        category: o.category.clone(),
        boolean: o.boolean,
        current: current.clone(),
        current_name: o.current_name(),
        choices: o.choices.clone(),
        on_off: false,
        on_value: String::new(),
        off_value: String::new(),
        is_on: false,
    };
    if !o.boolean && o.choices.len() == 2 {
        const ON: [&str; 4] = ["on", "true", "enabled", "yes"];
        const OFF: [&str; 4] = ["off", "false", "disabled", "no"];
        let is_word = |c: &Choice, words: &[&str]| {
            words
                .iter()
                .any(|&w| eq_ignoring_case(&c.name, w) || eq_ignoring_case(&c.value, w))
        };
        let (a, b) = (&o.choices[0], &o.choices[1]);
        let pair = if is_word(a, &ON) && is_word(b, &OFF) {
            Some((a, b))
        } else if is_word(b, &ON) && is_word(a, &OFF) {
            Some((b, a))
        } else {
            None
        };
        if let Some((on_choice, off_choice)) = pair {
            row.on_off = true;
            row.on_value = on_choice.value.clone();
            row.off_value = off_choice.value.clone();
            row.is_on = current == on_choice.value;
        }
    }
    row
}

/// Evaluates whether a permission request should be automatically approved under `mode`
/// (`"ask"`, `"edits"`, `"all"`). Returns the chosen `option_id` if auto-approved.
pub fn auto_answer(mode: &str, permission: &Permission) -> Option<String> {
    if mode != "edits" && mode != "all" {
        return None;
    }
    // A plan is always the user's to approve, whatever the mode.
    if !permission.plan.is_empty() || permission.kind == "switch_mode" {
        return None;
    }
    const EDITS: [&str; 5] = ["edit", "move", "read", "search", "think"];
    if mode == "edits" && !EDITS.contains(&permission.kind.as_str()) {
        return None;
    }
    for kind in ["allow_once", "allow_always"] {
        if let Some(opt) = permission.options.iter().find(|o| o.kind == kind) {
            return Some(opt.id.clone());
        }
    }
    None
}

/// Reconstructs the file text *before* a tool call's `diff` was applied, given `snapshot`
/// (the file's text when the snapshot was taken) and whether the call is already `done`.
///
/// Returns `(before_text, known)`.
pub fn text_before(snapshot: &str, diff: Option<&Diff>, done: bool) -> (String, bool) {
    let Some(diff) = diff else {
        return (snapshot.to_owned(), true);
    };
    if diff.new_text.is_empty() || diff.old_text == diff.new_text {
        return (snapshot.to_owned(), true);
    }
    let whole =
        utf16_len(&diff.old_text) < MAX_DIFF_CHARS && utf16_len(&diff.new_text) < MAX_DIFF_CHARS;
    let has_new = snapshot.contains(&diff.new_text);
    let has_old = !diff.old_text.is_empty() && snapshot.contains(&diff.old_text);
    if !has_new || has_old {
        let known = !(done && !has_new && !has_old);
        return (snapshot.to_owned(), known);
    }
    if !whole || snapshot.matches(&diff.new_text).count() != 1 {
        return (snapshot.to_owned(), !done);
    }
    let mut before = snapshot.to_owned();
    if let Some(pos) = before.find(&diff.new_text) {
        before.replace_range(pos..pos + diff.new_text.len(), &diff.old_text);
    }
    (before, true)
}

/// Resolves a file path relative to a Code project's `folder` (preserving absolute paths).
pub fn code_file(folder: &str, file: &str) -> String {
    if file.is_empty() || folder.is_empty() {
        return String::new();
    }
    if file.starts_with('/') {
        clean_path(file)
    } else {
        clean_path(&dir_file_path(folder, file))
    }
}

/// Resolves an agent-supplied path to a vault-relative path inside `root` (`None` if outside).
pub fn notebook_path(root: &str, path: &str) -> Option<String> {
    if root.is_empty() || path.is_empty() {
        return None;
    }
    let clean_root = clean_path(root).trim_end_matches('/').to_owned();
    let abs = if path.starts_with('/') {
        clean_path(path)
    } else {
        clean_path(&dir_file_path(&clean_root, path))
    };
    let rel = abs.strip_prefix(&clean_root)?;
    let rel = rel.strip_prefix('/')?;
    if rel.is_empty() {
        return None;
    }
    let norm = normalize_vault_path(rel);
    if norm.is_empty() || norm.starts_with("..") {
        None
    } else {
        Some(norm)
    }
}

/// Determines the [`DeviceKind`] from an optional test override and platform flags.
pub fn device_kind(override_env: Option<&str>, is_mobile: bool, is_browser: bool) -> DeviceKind {
    if is_mobile {
        return DeviceKind::Phone;
    }
    if is_browser {
        return DeviceKind::Browser;
    }
    override_env
        .and_then(device_kind_from)
        .unwrap_or(DeviceKind::Computer)
}

/// Whether this device publishes its conversations through a paired host (non-desktop devices).
pub fn publishes(kind: DeviceKind) -> bool {
    kind != DeviceKind::Computer
}

/// Checks whether a remote host supports the requested Code-mode `place`. Returns `Some(reason)`
/// if the host lacks required features.
pub fn host_refusal(place: &CodePlace, host_features: &[String]) -> Option<String> {
    if !place.remote || place.is_empty() {
        return None;
    }
    let host = if place.host_name.is_empty() {
        place.url.as_str()
    } else {
        place.host_name.as_str()
    };
    if place.is_scratch() && !host_features.iter().any(|f| f == SCRATCH_FEATURE) {
        return Some(tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 runs no threads without a project yet: update Brulion there, and share its agents again — or start the thread in a project of %1.",
            host
        ));
    }
    if !host_features.iter().any(|f| f == CODE_FEATURE) {
        return Some(tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 runs no threads of Code mode: update Brulion there, and share its agents again.",
            host
        ));
    }
    None
}

/// Localized explanation for a remote stream ending.
pub fn remote_end_text(host: &str, why: End, detail: &str) -> String {
    match why {
        End::AgentEnded => {
            if detail.is_empty() {
                tr!("brulion::shell::WorkspaceAgents", "it ended on %1", host)
            } else {
                tr!(
                    "brulion::shell::WorkspaceAgents",
                    "%1 (on %2)",
                    detail,
                    host
                )
            }
        }
        End::Unauthorized => tr!(
            "brulion::shell::WorkspaceAgents",
            "this device is no longer paired with %1 — pair it again in Settings → AI → AI agents",
            host
        ),
        End::Gone => tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 no longer knows this conversation's agent (it was started again) — try again",
            host
        ),
        End::Unreachable => tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 could not be reached for a while (%2) — is it on, and is this device in its network?",
            host,
            detail
        ),
        End::Refused => {
            if detail.is_empty() {
                tr!(
                    "brulion::shell::WorkspaceAgents",
                    "%1 did not start it",
                    host
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceAgents",
                    "%1 did not start it: %2",
                    host,
                    detail
                )
            }
        }
        End::Version => tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 runs another version of Brulion's agent server — update Brulion there and here",
            host
        ),
    }
}

/// Localized explanation for a remote HTTP error (pairing, info, turn recovery).
pub fn remote_error_text(address: &str, error: &RemoteError) -> String {
    match error.kind {
        RemoteErrorKind::None => String::new(),
        RemoteErrorKind::Network => tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 could not be reached (%2): is the computer on, and is this device in its network?",
            address,
            error.detail
        ),
        RemoteErrorKind::Unauthorized => tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 does not know this device: pair it again with a new code.",
            address
        ),
        RemoteErrorKind::Refused => match error.code.as_str() {
            "bad_code" => tr!(
                "brulion::shell::WorkspaceAgents",
                "That is not the code: run acp pair on the computer again and type the new one."
            ),
            "no_code" => tr!(
                "brulion::shell::WorkspaceAgents",
                "No pairing code is valid now: run acp pair on the computer (a code is valid for 10 minutes, once)."
            ),
            "too_many_tries" => tr!(
                "brulion::shell::WorkspaceAgents",
                "Too many tries: wait a minute, then pair with a new code."
            ),
            _ => tr!(
                "brulion::shell::WorkspaceAgents",
                "%1 refused: %2",
                address,
                error.detail
            ),
        },
        RemoteErrorKind::Server => tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 failed: %2",
            address,
            error.detail
        ),
        RemoteErrorKind::Malformed => tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 answered in a way Brulion does not understand (%2): is it the address of brulion-cli acp serve?",
            address,
            error.detail
        ),
        RemoteErrorKind::Version => tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 runs another version of Brulion's agent server: update Brulion there and here.",
            address
        ),
    }
}

/// Localized explanation for an ACP [`Failure`].
pub fn failure_text(name: &str, failure: &Failure) -> String {
    match failure.kind {
        FailureKind::Closed => {
            if failure.detail.is_empty() {
                tr!(
                    "brulion::shell::WorkspaceAgents",
                    "The AI agent “%1” stopped.",
                    name
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceAgents",
                    "The AI agent “%1” stopped: %2.",
                    name,
                    failure.detail
                )
            }
        }
        FailureKind::Version => tr!(
            "brulion::shell::WorkspaceAgents",
            "The AI agent “%1” speaks version %2 of the Agent Client Protocol, Brulion version %3.",
            name,
            failure.detail,
            brulion_acp::PROTOCOL_VERSION
        ),
        FailureKind::Error => {
            if failure.detail.is_empty() {
                tr!(
                    "brulion::shell::WorkspaceAgents",
                    "The AI agent “%1” failed.",
                    name
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceAgents",
                    "The AI agent “%1” failed: %2",
                    name,
                    failure.detail
                )
            }
        }
        FailureKind::Refusal => tr!(
            "brulion::shell::WorkspaceAgents",
            "The AI agent “%1” refused to answer.",
            name
        ),
        FailureKind::Empty => tr!(
            "brulion::shell::WorkspaceAgents",
            "The AI agent “%1” gave no answer (%2).",
            name,
            failure.detail
        ),
        FailureKind::Malformed => tr!(
            "brulion::shell::WorkspaceAgents",
            "The AI agent “%1” answered in a way Brulion does not understand: %2",
            name,
            failure.detail
        ),
    }
}

/// Builds a user-facing [`AgentQuestion`] from an ACP [`Permission`].
pub fn permission_question(agent_name: &str, permission: &Permission) -> AgentQuestion {
    let title = if permission.title.is_empty() {
        tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 asks for your permission.",
            agent_name
        )
    } else {
        tr!(
            "brulion::shell::WorkspaceAgents",
            "%1 asks: %2",
            agent_name,
            permission.title
        )
    };
    let mut q = AgentQuestion {
        title,
        details: permission.details.clone(),
        options: permission.options.iter().map(|o| o.name.clone()).collect(),
        option_ids: permission.options.iter().map(|o| o.id.clone()).collect(),
        diffs: permission.diffs.clone(),
        plan: permission.plan.clone(),
        kind: permission.kind.clone(),
        ..AgentQuestion::default()
    };
    // Parse JSON rawInput if details holds an object, producing human-readable summary fields.
    if permission.plan.is_empty()
        && let Ok(val) = brulion_qtjson::parse(permission.details.as_bytes())
    {
        let summary = describe_input(&val);
        if !summary.is_empty() {
            q.input_action = summary.action;
            q.input_description = summary.description;
            q.input_command = summary.command;
            q.input_fields = summary.fields;
        }
    }
    q
}

fn file_url(root: &str, rel_path: &str) -> String {
    let abs = if root.is_empty() {
        clean_path(rel_path)
    } else {
        clean_path(&dir_file_path(root, rel_path))
    };
    format!("file://{abs}")
}

// ---- stateful process & controller --------------------------------------------------------------

type OutboundLines = Rc<std::cell::RefCell<Vec<Vec<u8>>>>;
type PendingEvents = Rc<std::cell::RefCell<Vec<AgentEvent>>>;
type PendingRecoveries = Rc<std::cell::RefCell<Vec<(String, RemoteTurn, RemoteError)>>>;

#[derive(Debug, Clone)]
struct AppTunnelGrant {
    conversation: String,
    control: bool,
    chat: bool,
}

#[derive(Debug)]
struct RunningProcess {
    config: AgentConfig,
    client: Client,
    /// Local OS process id (`Some` for local agents).
    process_id: Option<u64>,
    /// Remote HTTP stream (`Some` for remote agents).
    remote: Option<RemoteStream>,
    /// Outbound line buffer collected from `Client`'s send closure.
    outbound: OutboundLines,
    /// Session handles granted for `_brulion/app` callbacks (handle -> grant).
    tunnel_grants: HashMap<String, AppTunnelGrant>,
}

/// Controller for all ACP agents (local and remote), their turns, questions, options,
/// per-turn file changes, approvals, and recovery.
#[derive(Debug)]
pub struct WorkspaceAgents {
    configs: Vec<AgentConfig>,
    /// agent_id -> running process/stream + ACP client
    processes: HashMap<String, RunningProcess>,
    /// local process_id -> agent_id
    by_process: HashMap<u64, String>,
    /// conversation path -> agent_id running its turn
    turns: HashMap<String, String>,
    /// conversation path -> agent_id of the most recently finished turn
    last_turns: HashMap<String, String>,
    /// conversations whose active turn is an agent-initiated own turn
    own_turns: HashSet<String>,
    /// conversation path -> CodePlace for the active turn
    turn_places: HashMap<String, CodePlace>,
    /// conversation path -> pending question
    questions: HashMap<String, AgentQuestion>,
    /// conversation path -> file snapshots taken during/before the turn
    changes: HashMap<String, Vec<FileChange>>,
    /// conversation path -> active background tool count
    background: HashMap<String, usize>,
    /// conversations granted chat tools (`brulion_app_chat_*`)
    chat_grants: HashMap<String, bool>,
    /// cached per-agent/conversation session options
    cached_options: HashMap<String, Vec<ConfigOption>>,
    /// persisted session ids: `agent_id::path` -> `session_id`
    session_ids: HashMap<String, String>,
    /// persisted remote turns awaiting recovery
    remote_turns: HashMap<String, RemoteTurnRecord>,
    /// agents currently running a health check
    checking: HashMap<String, bool>,
    /// async callbacks from remote HTTP calls (check, pair, recovery)
    pending_events: PendingEvents,
    /// remote turn recovery updates pushed by HTTP callbacks
    pending_recoveries: PendingRecoveries,
    events: Vec<AgentEvent>,
}

impl Default for WorkspaceAgents {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkspaceAgents {
    /// Creates an empty agent controller.
    pub fn new() -> Self {
        Self {
            configs: Vec::new(),
            processes: HashMap::new(),
            by_process: HashMap::new(),
            turns: HashMap::new(),
            last_turns: HashMap::new(),
            own_turns: HashSet::new(),
            turn_places: HashMap::new(),
            questions: HashMap::new(),
            changes: HashMap::new(),
            background: HashMap::new(),
            chat_grants: HashMap::new(),
            cached_options: HashMap::new(),
            session_ids: HashMap::new(),
            remote_turns: HashMap::new(),
            checking: HashMap::new(),
            pending_events: Rc::new(std::cell::RefCell::new(Vec::new())),
            pending_recoveries: Rc::new(std::cell::RefCell::new(Vec::new())),
            events: Vec::new(),
        }
    }

    /// Drains all emitted [`AgentEvent`]s in order.
    pub fn take_events(&mut self) -> Vec<AgentEvent> {
        let mut out = std::mem::take(&mut self.events);
        out.extend(self.pending_events.borrow_mut().drain(..));
        out
    }

    /// Replaces the configured agents, shutting down any removed or changed agents.
    pub fn set_agents(&mut self, agents: Vec<AgentConfig>, host: &mut dyn AgentHost) {
        let new_by_id: HashMap<&str, &AgentConfig> =
            agents.iter().map(|a| (a.id.as_str(), a)).collect();
        let to_stop: Vec<String> = self
            .processes
            .iter()
            .filter(|(id, p)| {
                new_by_id
                    .get(id.as_str())
                    .is_none_or(|cfg| !cfg.enabled || **cfg != p.config)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in to_stop {
            self.shutdown_process(&id, host);
        }
        self.configs = agents;
        self.events.push(AgentEvent::PartnersChanged);
    }

    /// Returns the currently configured agents.
    pub fn agents(&self) -> &[AgentConfig] {
        &self.configs
    }

    /// Finds an agent configuration by id or partner id (`"claude"` or `"acp:claude"`).
    pub fn find_agent(&self, id_or_partner: &str) -> Option<&AgentConfig> {
        let id = id_or_partner
            .strip_prefix(AGENT_PREFIX)
            .unwrap_or(id_or_partner);
        self.configs.iter().find(|a| a.id == id)
    }

    /// Lists enabled agents as [`PartnerInfo`] entries for the partner picker.
    pub fn partners(&self, supports_local: bool) -> Vec<PartnerInfo> {
        self.configs
            .iter()
            .filter(|a| a.enabled && (a.is_remote() || supports_local))
            .map(|a| PartnerInfo {
                id: a.partner_id(),
                name: a.display_label(),
                subtitle: if a.is_remote() {
                    a.host.clone()
                } else {
                    String::new()
                },
                is_agent: true,
                is_remote: a.is_remote(),
                available: true,
            })
            .collect()
    }

    /// Human-readable label for a partner id (`"acp:claude"` -> `"Claude Code"`).
    pub fn label(&self, partner: &str) -> String {
        if let Some(cfg) = self.find_agent(partner) {
            return cfg.display_label();
        }
        let id = agent_id(partner);
        if id.is_empty() {
            String::new()
        } else {
            id.to_owned()
        }
    }

    /// Picks the best agent partner for a Code-mode `place` (preferring `preferred` if matching).
    pub fn thread_partner_for(
        &self,
        place: &CodePlace,
        preferred: &str,
        supports_local: bool,
    ) -> String {
        let pref_id = agent_id(preferred.trim());
        let matches_place = |a: &AgentConfig| -> bool {
            if !a.enabled {
                return false;
            }
            if place.remote {
                a.is_remote() && (place.url.is_empty() || a.url == place.url)
            } else {
                !a.is_remote() && supports_local
            }
        };
        if !pref_id.is_empty()
            && let Some(a) = self
                .configs
                .iter()
                .find(|a| a.id == pref_id && matches_place(a))
        {
            return a.partner_id();
        }
        self.configs
            .iter()
            .find(|a| matches_place(a))
            .map(AgentConfig::partner_id)
            .unwrap_or_default()
    }

    /// Grants or revokes `brulion_app_chat_*` tools for `conversation`.
    pub fn grant_conversation(&mut self, conversation: &str, allow: bool) {
        if allow {
            self.chat_grants.insert(conversation.to_owned(), true);
        } else {
            self.chat_grants.remove(conversation);
        }
    }

    /// Loads persisted session ids and remote turn records from the notebook's local store.
    pub fn load_local_state(&mut self, host: &dyn NotebookHost) {
        self.session_ids.clear();
        if let Some(val) = host.local_get(SESSIONS_KEY) {
            for (k, v) in val.to_object().iter() {
                let sid = v.to_qstring();
                if !sid.is_empty() {
                    self.session_ids.insert(k.as_str().to_owned(), sid);
                }
            }
        }
        self.remote_turns.clear();
        if let Some(val) = host.local_get(REMOTE_TURNS_KEY) {
            for (k, v) in val.to_object().iter() {
                let o = v.to_object();
                let rec = RemoteTurnRecord {
                    path: k.as_str().to_owned(),
                    agent_id: o.value("agent").to_qstring(),
                    turn_id: o.value("turn").to_qstring(),
                    host_name: o.value("host").to_qstring(),
                };
                if !rec.agent_id.is_empty() && !rec.turn_id.is_empty() {
                    self.remote_turns.insert(k.as_str().to_owned(), rec);
                }
            }
        }
    }

    fn save_sessions(&self, host: &mut dyn NotebookHost) {
        let mut obj = Object::new();
        for (k, v) in &self.session_ids {
            obj.insert(k.as_str(), v.as_str());
        }
        host.local_set(SESSIONS_KEY, Value::Object(obj));
    }

    fn save_remote_turns(&self, host: &mut dyn NotebookHost) {
        let mut obj = Object::new();
        for (path, rec) in &self.remote_turns {
            let mut item = Object::new();
            item.insert("agent", rec.agent_id.as_str());
            item.insert("turn", rec.turn_id.as_str());
            item.insert("host", rec.host_name.as_str());
            obj.insert(path.as_str(), item);
        }
        host.local_set(REMOTE_TURNS_KEY, Value::Object(obj));
    }

    /// Returns the approval mode (`"ask"`, `"edits"`, `"all"`) for `path`.
    pub fn approvals(&self, path: &str, host: &dyn NotebookHost) -> String {
        let all = host
            .local_get(APPROVALS_KEY)
            .map(|v| v.to_object())
            .unwrap_or_default();
        let mode = if path.is_empty() {
            String::new()
        } else {
            all.value(path).to_qstring()
        };
        let chosen = if !mode.is_empty() {
            mode
        } else {
            all.value("").to_qstring()
        };
        if chosen == "edits" || chosen == "all" {
            chosen
        } else {
            "ask".to_owned()
        }
    }

    /// Persists the approval mode (`"ask"`, `"edits"`, `"all"`) for `path` (and as default).
    pub fn set_approvals(&mut self, path: &str, mode: &str, host: &mut dyn NotebookHost) {
        let value = if mode == "edits" || mode == "all" {
            mode
        } else {
            "ask"
        };
        let mut all = host
            .local_get(APPROVALS_KEY)
            .map(|v| v.to_object())
            .unwrap_or_default();
        all.insert("", value);
        if !path.is_empty() {
            all.insert(path, value);
        }
        while all.len() > 501 {
            let remove_key = all.keys().find(|k| !k.is_empty()).map(str::to_owned);
            if let Some(k) = remove_key {
                all.remove(&k);
            } else {
                break;
            }
        }
        host.local_set(APPROVALS_KEY, Value::Object(all));
        self.events.push(AgentEvent::ApprovalsChanged);
    }

    /// Starts an agent turn for `path` using `partner` (`"acp:<id>"`).
    ///
    /// Returns `Ok(())` once the prompt has been dispatched to the ACP client, or `Err(reason)`
    /// immediately on configuration/platform refusal.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        &mut self,
        path: &str,
        partner: &str,
        history: &[HistoryMessage],
        page: &str,
        place: &CodePlace,
        is_child: bool,
        host: &mut dyn ChatHost,
    ) -> Result<(), String> {
        if history.is_empty() {
            return Err(tr!(
                "brulion::shell::WorkspaceAgents",
                "There is no question to answer: write one."
            ));
        }
        let id = agent_id(partner).to_owned();
        let Some(cfg) = self.find_agent(&id).cloned() else {
            return Err(tr!(
                "brulion::shell::WorkspaceAgents",
                "The AI agent “%1” is not set up on this device: add it in Settings → AI → AI agents, or choose another partner.",
                id
            ));
        };
        if !cfg.is_remote() && !host.supports_local_agents() {
            return Err(tr!(
                "brulion::shell::WorkspaceAgents",
                "AI agents run only in the desktop app: on this device an agent on another computer can answer (Settings → AI → AI agents), or choose another partner."
            ));
        }
        if !cfg.is_remote() && cfg.command.trim().is_empty() {
            return Err(tr!(
                "brulion::shell::WorkspaceAgents",
                "The AI agent “%1” has no command: set it in Settings → AI → AI agents.",
                cfg.display_label()
            ));
        }
        if !place.is_empty() && !place.remote && !host.supports_local_agents() {
            return Err(tr!(
                "brulion::shell::WorkspaceAgents",
                "This project's folder is on this device, where AI agents do not run: open it on a computer, or add its folder there and share that computer's agents."
            ));
        }
        if place.remote && !cfg.is_remote() {
            return Err(tr!(
                "brulion::shell::WorkspaceAgents",
                "The project “%1” is on %2: pair this device with an AI agent shared there (Settings → AI → AI agents).",
                place.project_name,
                place.host_name
            ));
        }
        if !place.is_empty() && !place.remote && cfg.is_remote() {
            return Err(tr!(
                "brulion::shell::WorkspaceAgents",
                "A thread of a project runs with an AI agent of this computer: choose one of them."
            ));
        }

        // Ensure process/stream exists.
        self.ensure_process(&cfg, host)?;

        // Check remote host feature refusal if stream is already started.
        if place.remote
            && let Some(p) = self.processes.get(&cfg.id)
            && let Some(ref stream) = p.remote
            && stream.is_started()
            && let Some(refused) = host_refusal(place, &stream.host_features())
        {
            return Err(refused);
        }

        let conv_name = strip_markdown_extension(path);
        let chat_granted = !is_child && self.chat_grants.get(path).copied().unwrap_or(false);
        let app_control = cfg.app_control && host.app_control_enabled() && !is_child;

        let cwd = if !place.is_empty() {
            place.folder.clone()
        } else if cfg.is_remote() {
            cfg.root.clone()
        } else {
            host.root().to_owned()
        };

        let mut input = TurnInput {
            cwd: cwd.clone(),
            ..TurnInput::default()
        };

        // Attach local MCP server when running locally.
        if !cfg.is_remote()
            && let Some(mcp) = host.mcp_server_command(path, app_control)
        {
            input.mcp_servers.push(mcp);
        }

        // Build session_meta for remote app tunnel and/or remote Code mode.
        if cfg.is_remote() && (app_control || chat_granted) {
            let handle = format!("h_{}", random_text("0123456789abcdef", 12));
            if let Some(p) = self.processes.get_mut(&cfg.id) {
                p.tunnel_grants.insert(
                    handle.clone(),
                    AppTunnelGrant {
                        conversation: path.to_owned(),
                        control: app_control,
                        chat: chat_granted,
                    },
                );
            }
            let session = AppSession {
                handle,
                control: app_control,
                chat: chat_granted,
            };
            input.session_meta.insert(APP_META_KEY, session.to_json());
        }
        if place.remote {
            input
                .session_meta
                .insert(CODE_META_KEY, place.to_code_session().to_json());
        }

        // Resume persisted session if available.
        let session_key = format!("{}::{path}", cfg.id);
        if let Some(sid) = self.session_ids.get(&session_key) {
            input.resume = sid.clone();
        }

        // Attach saved config options for this conversation/agent.
        if let Some(opts) = self.saved_option_values(&cfg.id, path, host) {
            input.config = opts;
        }

        // Turn id for checkpointing and remote recovery.
        let turn_id = format!("t_{}", random_text("0123456789abcdef", 16));
        input.turn_id = turn_id.clone();

        // Build prompt blocks (newest message + images + Code @-mentions).
        let newest = history.last().expect("history checked non-empty");
        input.prompt.push(Block::text_block(&newest.content));
        let root_for_urls = if cfg.is_remote() {
            cfg.root.as_str()
        } else {
            host.root()
        };
        for pic in &newest.images {
            let url = file_url(root_for_urls, pic);
            let name = basename(pic);
            if let Some(bytes) = host.read_binary(pic) {
                let mime = mime_for_picture(pic);
                input.prompt.push(Block::image(&bytes, mime, &url, name));
            } else {
                input.prompt.push(Block::link(&url, name, ""));
            }
        }
        if !place.is_empty() && !place.folder.is_empty() {
            let mut linked = 0usize;
            for named in mentioned_paths(&newest.content) {
                if linked >= MAX_CODE_MENTIONS {
                    break;
                }
                let rel = relative_inside(&place.folder, &named);
                if rel.is_empty() {
                    continue;
                }
                let abs = code_file(&place.folder, &rel);
                if host.disk_file_exists(&abs) {
                    input
                        .prompt
                        .push(Block::link(&format!("file://{abs}"), basename(&rel), ""));
                    linked += 1;
                }
            }
        }

        // First prompt: preamble + transcript of earlier messages + newest prompt.
        let preamble = if !place.is_empty() {
            code_context(
                &place.project_name,
                &place.folder,
                &place.branch,
                app_control,
                chat_granted,
                &place.pull_request,
            )
        } else {
            let has_tools = !input.mcp_servers.is_empty() || cfg.is_remote();
            context(
                root_for_urls,
                conv_name,
                page,
                has_tools,
                app_control,
                chat_granted,
                "",
            )
        };
        input.first_prompt.push(Block::text_block(&preamble));
        let prev = transcript(history);
        if !prev.is_empty() {
            input.first_prompt.push(Block::text_block(&prev));
        }
        input.first_prompt.extend(input.prompt.clone());

        // Track active turn.
        self.turns.insert(path.to_owned(), cfg.id.clone());
        self.last_turns.remove(path);
        self.own_turns.remove(path);
        self.turn_places.insert(path.to_owned(), place.clone());
        self.questions.remove(path);
        self.changes.remove(path);

        if cfg.is_remote() {
            self.remote_turns.insert(
                path.to_owned(),
                RemoteTurnRecord {
                    path: path.to_owned(),
                    agent_id: cfg.id.clone(),
                    turn_id,
                    host_name: cfg.host.clone(),
                },
            );
            self.save_remote_turns(host);
            self.events.push(AgentEvent::RemoteTurnsChanged);
        }

        if let Some(p) = self.processes.get_mut(&cfg.id) {
            p.client.prompt(path, input);
        }
        self.flush_outbound(&cfg.id, host);
        self.drain_client_events(&cfg.id, host);
        self.events.push(AgentEvent::Status {
            path: path.to_owned(),
            text: tr!(
                "brulion::shell::WorkspaceAgents",
                "%1 is working…",
                cfg.display_label()
            ),
        });
        Ok(())
    }

    /// Stops a running agent turn for `path`.
    pub fn stop(&mut self, path: &str, host: &mut dyn ChatHost) {
        if let Some(rec) = self.remote_turns.remove(path) {
            if let Some(cfg) = self.find_agent(&rec.agent_id).cloned()
                && let Some(http) = host.http()
            {
                let base = normalize_remote_base(&cfg.url);
                if base.is_valid() {
                    let session_key = format!("{}::{path}", cfg.id);
                    let session = self
                        .session_ids
                        .get(&session_key)
                        .map(String::as_str)
                        .unwrap_or(&rec.turn_id);
                    cancel_remote_turn(http.as_ref(), &base, &cfg.token, session);
                }
            }
            self.save_remote_turns(host);
            self.events.push(AgentEvent::RemoteTurnsChanged);
        }
        let Some(agent_id) = self.turns.remove(path) else {
            return;
        };
        self.turn_places.remove(path);
        if self.questions.remove(path).is_some() {
            self.events.push(AgentEvent::QuestionChanged {
                path: path.to_owned(),
            });
        }
        if let Some(p) = self.processes.get_mut(&agent_id) {
            p.client.cancel(path);
        }
        self.flush_outbound(&agent_id, host);
        self.drain_client_events(&agent_id, host);
    }

    /// Whether `path` currently has a running agent turn.
    pub fn running(&self, path: &str) -> bool {
        self.turns.contains_key(path)
    }

    /// Lists all conversations with running turns.
    pub fn running_paths(&self) -> Vec<String> {
        self.turns.keys().cloned().collect()
    }

    /// Answers a pending permission or sign-in question for `path`.
    pub fn answer(
        &mut self,
        path: &str,
        option_index_or_id: &str,
        host: &mut dyn ChatHost,
    ) -> bool {
        let Some(q) = self.questions.get(path).cloned() else {
            return false;
        };
        // Resolve by option id, label, or 0-based index string.
        let resolved_id = if q.option_ids.iter().any(|id| id == option_index_or_id) {
            option_index_or_id.to_owned()
        } else if let Some(pos) = q.options.iter().position(|n| n == option_index_or_id) {
            q.option_ids.get(pos).cloned().unwrap_or_default()
        } else if let Ok(idx) = option_index_or_id.parse::<usize>() {
            q.option_ids.get(idx).cloned().unwrap_or_default()
        } else {
            return false;
        };
        if resolved_id.is_empty() {
            return false;
        }

        // Recovered remote turn question answered over HTTP.
        if !q.remote_turn_id.is_empty() {
            if let Some(rec) = self.remote_turns.get(path).cloned()
                && let Some(cfg) = self.find_agent(&rec.agent_id).cloned()
                && let Some(http) = host.http()
            {
                let base = normalize_remote_base(&cfg.url);
                if base.is_valid() {
                    let events = Rc::clone(&self.pending_events);
                    let p = path.to_owned();
                    let label = cfg.display_label();
                    let session_key = format!("{}::{path}", cfg.id);
                    let session = self
                        .session_ids
                        .get(&session_key)
                        .map(String::as_str)
                        .unwrap_or(&q.remote_turn_id);
                    answer_remote_question(
                        http.as_ref(),
                        &base,
                        &cfg.token,
                        session,
                        &q.remote_question_id,
                        &resolved_id,
                        Box::new(move |_turn, err| {
                            if err.failed() {
                                events.borrow_mut().push(AgentEvent::Status {
                                    path: p,
                                    text: tr!(
                                        "brulion::shell::WorkspaceAgents",
                                        "Your answer did not reach %1: answer again.",
                                        label
                                    ),
                                });
                            }
                        }),
                    );
                }
            }
            self.questions.remove(path);
            self.events.push(AgentEvent::QuestionChanged {
                path: path.to_owned(),
            });
            return true;
        }

        let Some(agent_id) = self.turns.get(path).cloned() else {
            return false;
        };
        let is_sign_in = q.sign_in;
        self.questions.remove(path);
        self.events.push(AgentEvent::QuestionChanged {
            path: path.to_owned(),
        });

        if let Some(p) = self.processes.get_mut(&agent_id) {
            if is_sign_in {
                if resolved_id == "__cancel__" {
                    p.client.cancel(path);
                } else {
                    p.client.authenticate(path, &resolved_id);
                }
            } else {
                p.client.answer(path, &resolved_id);
            }
        }
        self.flush_outbound(&agent_id, host);
        self.drain_client_events(&agent_id, host);
        true
    }

    /// Pending question for `path`, if any.
    pub fn question(&self, path: &str) -> Option<&AgentQuestion> {
        self.questions.get(path)
    }

    fn tools_for(&self, agent_id: &str, path: &str) -> Vec<ToolCall> {
        let Some(p) = self.processes.get(agent_id) else {
            return Vec::new();
        };
        let Some(turn) = p.client.turn(path).or_else(|| p.client.last_turn(path)) else {
            return Vec::new();
        };
        turn.tools
            .iter()
            .map(|t| {
                let mut copy = t.clone();
                copy.output = plain_output(&copy.output);
                copy
            })
            .collect()
    }

    fn plan_for(&self, agent_id: &str, path: &str) -> Vec<PlanEntry> {
        let Some(p) = self.processes.get(agent_id) else {
            return Vec::new();
        };
        p.client
            .turn(path)
            .or_else(|| p.client.last_turn(path))
            .map(|t| t.plan.clone())
            .unwrap_or_default()
    }

    /// Tool calls of the active (or last finished) turn of `path`.
    pub fn tools(&self, path: &str) -> Vec<ToolCall> {
        let Some(agent_id) = self.turns.get(path).or_else(|| self.last_turns.get(path)) else {
            return Vec::new();
        };
        self.tools_for(agent_id, path)
    }

    /// Plan steps of the active (or last finished) turn of `path`.
    pub fn plan(&self, path: &str) -> Vec<PlanEntry> {
        let Some(agent_id) = self.turns.get(path).or_else(|| self.last_turns.get(path)) else {
            return Vec::new();
        };
        self.plan_for(agent_id, path)
    }

    /// Raw [`ConfigOption`]s for `path` (or cached options for `partner`).
    pub fn raw_options(&self, path: &str, partner: &str) -> Vec<ConfigOption> {
        let id = self
            .turns
            .get(path)
            .map(String::as_str)
            .unwrap_or_else(|| agent_id(partner));
        if let Some(p) = self.processes.get(id) {
            let info = p.client.session(path);
            if !info.options.is_empty() {
                return info.options;
            }
        }
        self.cached_options.get(id).cloned().unwrap_or_default()
    }

    /// Session options for `path` (or cached options for `partner`).
    pub fn options(&self, path: &str, partner: &str) -> Vec<AgentOptionRow> {
        self.raw_options(path, partner)
            .iter()
            .map(agent_option_row)
            .collect()
    }

    /// Model picker display name and grouped rows derived from the `model` option of
    /// `path` / `partner`.
    pub fn model_picker(
        &self,
        path: &str,
        partner: &str,
        query: &str,
        toggled: &[String],
    ) -> (String, Vec<brulion_acp::ModelRow>) {
        let opts = self.raw_options(path, partner);
        let Some(model_opt) = opts.iter().find(|o| o.category == "model") else {
            return (String::new(), Vec::new());
        };
        let current_val = model_opt.current.to_qstring();
        let current = model_opt
            .choices
            .iter()
            .find(|c| c.value == current_val)
            .map(|c| model_name(c).name)
            .unwrap_or_else(|| model_opt.current_name());
        let picker = model_rows(model_opt, query, toggled);
        (current, picker)
    }

    /// Sets an option (`option_id` -> `value`) on `path`'s session and persists it locally.
    pub fn set_option(
        &mut self,
        path: &str,
        partner: &str,
        option_id: &str,
        value: Value,
        host: &mut dyn ChatHost,
    ) -> bool {
        let id = self
            .turns
            .get(path)
            .cloned()
            .unwrap_or_else(|| agent_id(partner).to_owned());
        if id.is_empty() || option_id.is_empty() {
            return false;
        }
        // Persist in device-local options store.
        let mut all = host
            .local_get(OPTIONS_KEY)
            .map(|v| v.to_object())
            .unwrap_or_default();
        let store_key = format!("{id}::{path}");
        let mut entry = all.value(&store_key).to_object();
        entry.insert(option_id, value.clone());
        all.insert(store_key.as_str(), entry);
        host.local_set(OPTIONS_KEY, Value::Object(all));

        let sent = if let Some(p) = self.processes.get_mut(&id)
            && p.client.has_session(path)
        {
            p.client.set_option(path, option_id, value);
            true
        } else {
            false
        };
        if sent {
            self.flush_outbound(&id, host);
            self.drain_client_events(&id, host);
        }
        self.events.push(AgentEvent::SessionChanged {
            path: path.to_owned(),
        });
        true
    }

    /// Slash commands offered by the agent for `path`.
    pub fn commands(&self, path: &str, partner: &str) -> Vec<Command> {
        let id = self
            .turns
            .get(path)
            .map(String::as_str)
            .unwrap_or_else(|| agent_id(partner));
        self.processes
            .get(id)
            .map(|p| p.client.session(path).commands)
            .unwrap_or_default()
    }

    /// Formatted usage text for `path`.
    pub fn usage(&self, path: &str, partner: &str) -> String {
        let id = self
            .turns
            .get(path)
            .map(String::as_str)
            .unwrap_or_else(|| agent_id(partner));
        self.processes
            .get(id)
            .map(|p| usage_text(&p.client.session(path).usage))
            .unwrap_or_default()
    }

    /// Background tool count for `path`.
    pub fn background_count(&self, path: &str) -> usize {
        self.background.get(path).copied().unwrap_or(0)
    }

    /// File changes recorded during the last turn of `path`.
    pub fn changes(&self, path: &str) -> &[FileChange] {
        self.changes.get(path).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Paths of files changed during the last turn of `path`.
    pub fn changed_files(&self, path: &str) -> Vec<String> {
        self.changes(path).iter().map(|c| c.path.clone()).collect()
    }

    /// Discards the recorded change list for `path`.
    pub fn forget_changes(&mut self, path: &str) {
        if self.changes.remove(path).is_some() {
            self.events.push(AgentEvent::ChangesChanged {
                path: path.to_owned(),
            });
        }
    }

    /// Undoes the files changed during the last turn of `path` (restoring previous text or
    /// removing newly created files, skipping files whose `before` text is unknown).
    pub fn undo_changes(&mut self, path: &str, host: &mut dyn ChatHost) -> UndoReport {
        let Some(list) = self.changes.remove(path) else {
            return UndoReport::default();
        };
        let mut report = UndoReport::default();
        let mut changed_notes = Vec::new();

        for change in list.into_iter().rev() {
            if !change.known {
                report.skipped += 1;
                continue;
            }
            if change.is_note {
                if change.existed_before {
                    if host.write(&change.path, &change.before).is_ok() {
                        report.restored += 1;
                        report.paths.push(change.path.clone());
                        changed_notes.push(change.path);
                    } else {
                        report.skipped += 1;
                    }
                } else if host.remove(&change.path).is_ok() {
                    report.deleted += 1;
                    report.paths.push(change.path.clone());
                    changed_notes.push(change.path);
                } else {
                    report.skipped += 1;
                }
            } else if change.existed_before {
                if host.write_disk_file(&change.path, &change.before).is_ok() {
                    report.restored += 1;
                    report.paths.push(change.path);
                } else {
                    report.skipped += 1;
                }
            } else if host.remove_disk_file(&change.path).is_ok() {
                report.deleted += 1;
                report.paths.push(change.path);
            } else {
                report.skipped += 1;
            }
        }

        if !changed_notes.is_empty() {
            self.events.push(AgentEvent::NotesChanged {
                paths: changed_notes,
            });
        }
        self.events.push(AgentEvent::ChangesChanged {
            path: path.to_owned(),
        });
        report
    }

    /// Starts a connectivity/handshake check for `agent_id`.
    pub fn check(&mut self, agent_id: &str, host: &mut dyn ChatHost) {
        let Some(cfg) = self.find_agent(agent_id).cloned() else {
            self.events.push(AgentEvent::Checked {
                agent_id: agent_id.to_owned(),
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceAgents",
                    "The AI agent is not set up on this device any more."
                ),
            });
            return;
        };
        if cfg.is_remote() {
            let Some(http) = host.http() else {
                self.events.push(AgentEvent::Checked {
                    agent_id: cfg.id,
                    ok: false,
                    message: tr!(
                        "brulion::shell::WorkspaceAgents",
                        "An AI agent on another computer cannot be reached from here."
                    ),
                });
                return;
            };
            let base = normalize_remote_base(&cfg.url);
            if !base.is_valid() {
                self.events.push(AgentEvent::Checked {
                    agent_id: cfg.id,
                    ok: false,
                    message: tr!(
                        "brulion::shell::WorkspaceAgents",
                        "“%1” is no address of a computer: type it as the computer shows it (https://agent.example.com).",
                        cfg.url
                    ),
                });
                return;
            }
            let events = Rc::clone(&self.pending_events);
            let id = cfg.id.clone();
            let remote_agent = cfg.remote_agent.clone();
            let display_name = cfg.display_label();
            let addr = cfg.url.clone();
            fetch_remote_info(
                http.as_ref(),
                &base,
                &cfg.token,
                Box::new(move |info, err| {
                    if err.failed() {
                        events.borrow_mut().push(AgentEvent::Checked {
                            agent_id: id,
                            ok: false,
                            message: remote_error_text(&addr, &err),
                        });
                        return;
                    }
                    let host_name = if info.host.is_empty() {
                        addr.clone()
                    } else {
                        info.host.clone()
                    };
                    if info.agents.is_empty() {
                        events.borrow_mut().push(AgentEvent::Checked {
                            agent_id: id,
                            ok: false,
                            message: tr!(
                                "brulion::shell::WorkspaceAgents",
                                "%1 offers no agent: start acp serve there with --agent.",
                                host_name
                            ),
                        });
                        return;
                    }
                    if !remote_agent.is_empty() && !info.agents.iter().any(|a| a.id == remote_agent)
                    {
                        events.borrow_mut().push(AgentEvent::Checked {
                            agent_id: id,
                            ok: false,
                            message: tr!(
                                "brulion::shell::WorkspaceAgents",
                                "%1 no longer offers that agent.",
                                host_name
                            ),
                        });
                        return;
                    }
                    events.borrow_mut().push(AgentEvent::Checked {
                        agent_id: id,
                        ok: true,
                        message: tr!(
                            "brulion::shell::WorkspaceAgents",
                            "%1 works (%2).",
                            display_name,
                            host_name
                        ),
                    });
                }),
            );
            return;
        }

        if cfg.command.trim().is_empty() {
            self.events.push(AgentEvent::Checked {
                agent_id: cfg.id.clone(),
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceAgents",
                    "The AI agent “%1” has no command: set it in Settings → AI → AI agents.",
                    cfg.display_label()
                ),
            });
            return;
        }
        if host.root().is_empty() {
            self.events.push(AgentEvent::Checked {
                agent_id: cfg.id,
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceAgents",
                    "Open a notebook first: the agent works in its folder."
                ),
            });
            return;
        }
        if let Err(err) = self.ensure_process(&cfg, host) {
            self.events.push(AgentEvent::Checked {
                agent_id: cfg.id,
                ok: false,
                message: err,
            });
            return;
        }
        self.checking.insert(cfg.id.clone(), true);
        let input = TurnInput {
            cwd: host.root().to_owned(),
            ..TurnInput::default()
        };
        if let Some(p) = self.processes.get_mut(&cfg.id) {
            p.client.open(CHECK_KEY, input);
        }
        self.flush_outbound(&cfg.id, host);
        self.drain_client_events(&cfg.id, host);
    }

    /// Pairs this device with a remote `brulion-cli acp serve` host at `address` using `code`.
    pub fn pair(&mut self, address: &str, code: &str, device_name: &str, host: &mut dyn AgentHost) {
        let base = normalize_remote_base(address);
        if !base.is_valid() {
            self.events.push(AgentEvent::Paired {
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceAgents",
                    "“%1” is no address of a computer: type it as the computer shows it (https://agent.example.com).",
                    address
                ),
                agents: Vec::new(),
            });
            return;
        }
        let Some(http) = host.http() else {
            self.events.push(AgentEvent::Paired {
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceAgents",
                    "An AI agent on another computer cannot be reached from here."
                ),
                agents: Vec::new(),
            });
            return;
        };
        let events = Rc::clone(&self.pending_events);
        let http_for_info = Rc::clone(&http);
        let base_for_info = base.clone();
        let url_str = base.to_encoded();
        let addr_label = address.to_owned();
        pair_remote(
            http.as_ref(),
            &base,
            code,
            device_name,
            Box::new(move |pairing, err| {
                if err.failed() {
                    events.borrow_mut().push(AgentEvent::Paired {
                        ok: false,
                        message: remote_error_text(&addr_label, &err),
                        agents: Vec::new(),
                    });
                    return;
                }
                let token = pairing.token;
                let token_for_cb = token.clone();
                fetch_remote_info(
                    http_for_info.as_ref(),
                    &base_for_info,
                    &token,
                    Box::new(move |info, err| {
                        if err.failed() {
                            events.borrow_mut().push(AgentEvent::Paired {
                                ok: false,
                                message: remote_error_text(&addr_label, &err),
                                agents: Vec::new(),
                            });
                            return;
                        }
                        let host_name = if info.host.is_empty() {
                            addr_label.clone()
                        } else {
                            info.host.clone()
                        };
                        if info.agents.is_empty() {
                            events.borrow_mut().push(AgentEvent::Paired {
                                ok: false,
                                message: tr!(
                                    "brulion::shell::WorkspaceAgents",
                                    "%1 offers no agent: start acp serve there with --agent.",
                                    host_name
                                ),
                                agents: Vec::new(),
                            });
                            return;
                        }
                        let mut added = Vec::new();
                        let mut names = Vec::new();
                        for a in &info.agents {
                            let id = format!(
                                "{}-{}",
                                brulion_acp::project_slug(&host_name),
                                brulion_acp::project_slug(&a.id)
                            );
                            let display = if a.name.is_empty() {
                                a.id.clone()
                            } else {
                                a.name.clone()
                            };
                            names.push(display.clone());
                            let mut cfg = AgentConfig::remote(
                                id,
                                display,
                                url_str.clone(),
                                token_for_cb.clone(),
                                host_name.clone(),
                                a.id.clone(),
                            );
                            cfg.root = info.root.clone();
                            added.push(cfg);
                        }
                        events.borrow_mut().push(AgentEvent::Paired {
                            ok: true,
                            message: tr!(
                                "brulion::shell::WorkspaceAgents",
                                "Paired with %1: %2.",
                                host_name,
                                names.join(", ")
                            ),
                            agents: added,
                        });
                    }),
                );
            }),
        );
    }

    /// Conversations with unfinished remote turns that can be recovered after restart.
    pub fn recoverable(&self) -> Vec<String> {
        self.remote_turns.keys().cloned().collect()
    }

    /// Summary of active/recoverable remote turns.
    pub fn remote_work(&self) -> Vec<RemoteWork> {
        self.remote_turns
            .values()
            .map(|r| {
                let agent_name = self
                    .find_agent(&r.agent_id)
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| r.agent_id.clone());
                let status = tr!(
                    "brulion::shell::WorkspaceAgents",
                    "%1 is still working on %2…",
                    agent_name,
                    r.host_name
                );
                RemoteWork {
                    path: r.path.clone(),
                    agent_name,
                    host_name: r.host_name.clone(),
                    status,
                }
            })
            .collect()
    }

    /// Polls the remote host for a saved turn of `path` after reconnect/restart.
    pub fn recover(&mut self, path: &str, host: &mut dyn ChatHost) -> bool {
        let Some(rec) = self.remote_turns.get(path).cloned() else {
            return false;
        };
        let Some(cfg) = self.find_agent(&rec.agent_id).cloned() else {
            self.remote_turns.remove(path);
            self.save_remote_turns(host);
            self.events.push(AgentEvent::Failed {
                path: path.to_owned(),
                error: tr!(
                    "brulion::shell::WorkspaceAgents",
                    "The AI agent is not set up on this device any more."
                ),
            });
            return false;
        };
        let Some(http) = host.http() else {
            return false;
        };
        let base = normalize_remote_base(&cfg.url);
        if !base.is_valid() {
            return false;
        }
        let session_key = format!("{}::{path}", cfg.id);
        let session = self
            .session_ids
            .get(&session_key)
            .map(String::as_str)
            .unwrap_or(&rec.turn_id);
        let out = Rc::clone(&self.pending_recoveries);
        let p = path.to_owned();
        fetch_remote_turn(
            http.as_ref(),
            &base,
            &cfg.token,
            session,
            REMOTE_WAIT_SECONDS,
            Box::new(move |turn, err| {
                out.borrow_mut().push((p, turn, err));
            }),
        );
        true
    }

    /// Remote terminal connection details for a remote Code thread, if paired.
    pub fn remote_terminal_of(&self, place: &CodePlace) -> Option<RemoteTerminalTarget> {
        if !place.remote || place.is_empty() {
            return None;
        }
        let cfg = self
            .configs
            .iter()
            .find(|a| a.enabled && a.is_remote() && (place.url.is_empty() || a.url == place.url))?;
        Some(RemoteTerminalTarget {
            url: cfg.url.clone(),
            token: cfg.token.clone(),
            host_name: cfg.host.clone(),
            session: place.to_code_session(),
        })
    }

    /// Feeds bytes received from a local agent process's stdout.
    pub fn on_process_output(&mut self, process_id: u64, bytes: &[u8], host: &mut dyn ChatHost) {
        let Some(agent_id) = self.by_process.get(&process_id).cloned() else {
            return;
        };
        if let Some(p) = self.processes.get_mut(&agent_id) {
            p.client.received(bytes);
        }
        self.flush_outbound(&agent_id, host);
        self.drain_client_events(&agent_id, host);
    }

    /// Handles a local agent process exiting or crashing.
    pub fn on_process_exit(
        &mut self,
        process_id: u64,
        exit_code: Option<i32>,
        crashed: bool,
        host: &mut dyn ChatHost,
    ) {
        let Some(agent_id) = self.by_process.remove(&process_id) else {
            return;
        };
        let why = if crashed {
            tr!("brulion::shell::WorkspaceAgents", "it crashed")
        } else if let Some(code) = exit_code {
            tr!(
                "brulion::shell::WorkspaceAgents",
                "it ended with code %1",
                code
            )
        } else {
            tr!("brulion::shell::WorkspaceAgents", "it was stopped")
        };
        if let Some(p) = self.processes.get_mut(&agent_id) {
            p.process_id = None;
            p.client.closed(&why);
        }
        self.drain_client_events(&agent_id, host);
        self.processes.remove(&agent_id);
    }

    /// Drives all ACP client timers, remote stream timers/events, and pending HTTP recovery callbacks.
    pub fn tick(&mut self, host: &mut dyn ChatHost) {
        let ids: Vec<String> = self.processes.keys().cloned().collect();
        for id in ids {
            let stream_events = self
                .processes
                .get(&id)
                .and_then(|p| p.remote.as_ref())
                .map(|s| {
                    s.run_timers();
                    s.take_events()
                })
                .unwrap_or_default();

            let mut ended_remote = false;
            for ev in stream_events {
                match ev {
                    StreamEvent::Started { root } => {
                        if let Some(p) = self.processes.get_mut(&id)
                            && !root.is_empty()
                        {
                            p.config.root = root;
                        }
                    }
                    StreamEvent::Received { bytes } => {
                        if let Some(p) = self.processes.get_mut(&id) {
                            p.client.received(&bytes);
                        }
                    }
                    StreamEvent::Ended { why, detail, .. } => {
                        ended_remote = true;
                        let host_name = self
                            .processes
                            .get(&id)
                            .map(|p| p.config.host.clone())
                            .unwrap_or_default();
                        let text = remote_end_text(&host_name, why, &detail);
                        if let Some(p) = self.processes.get_mut(&id) {
                            p.client.closed(&text);
                        }
                    }
                }
            }

            if let Some(p) = self.processes.get_mut(&id) {
                p.client.run_timers();
            }
            self.flush_outbound(&id, host);
            self.drain_client_events(&id, host);
            if ended_remote {
                self.processes.remove(&id);
            }
        }

        // Apply recovered remote turn responses.
        let recoveries: Vec<_> = self.pending_recoveries.borrow_mut().drain(..).collect();
        for (path, turn, err) in recoveries {
            self.apply_recovery(&path, turn, err, host);
        }
    }

    /// Earliest monotonic millisecond when [`Self::tick`] should be called next.
    pub fn next_timer_ms(&self) -> Option<u64> {
        let mut min: Option<u64> = None;
        for p in self.processes.values() {
            if let Some(t) = p.client.next_timer_ms() {
                min = Some(min.map_or(t, |m| m.min(t)));
            }
            if let Some(ref s) = p.remote
                && let Some(t) = s.next_timer_ms()
            {
                min = Some(min.map_or(t, |m| m.min(t)));
            }
        }
        min
    }

    /// Handles a conversation rename so active turns, questions, sessions, and changes follow it.
    pub fn on_renamed(&mut self, from: &str, to: &str, host: &mut dyn NotebookHost) {
        let mut renamed_client = false;
        if let Some(agent_id) = self.turns.remove(from) {
            self.turns.insert(to.to_owned(), agent_id.clone());
            if let Some(p) = self.processes.get_mut(&agent_id) {
                p.client.rename(from, to);
                renamed_client = true;
            }
        }
        if let Some(agent_id) = self.last_turns.remove(from) {
            self.last_turns.insert(to.to_owned(), agent_id.clone());
            if !renamed_client && let Some(p) = self.processes.get_mut(&agent_id) {
                p.client.rename(from, to);
            }
        }
        if self.own_turns.remove(from) {
            self.own_turns.insert(to.to_owned());
        }
        if let Some(place) = self.turn_places.remove(from) {
            self.turn_places.insert(to.to_owned(), place);
        }
        if let Some(q) = self.questions.remove(from) {
            self.questions.insert(to.to_owned(), q);
        }
        if let Some(c) = self.changes.remove(from) {
            self.changes.insert(to.to_owned(), c);
        }
        if let Some(b) = self.background.remove(from) {
            self.background.insert(to.to_owned(), b);
        }
        if let Some(g) = self.chat_grants.remove(from) {
            self.chat_grants.insert(to.to_owned(), g);
        }
        if let Some(mut rec) = self.remote_turns.remove(from) {
            rec.path = to.to_owned();
            self.remote_turns.insert(to.to_owned(), rec);
            self.save_remote_turns(host);
        }
        let suffix = format!("::{from}");
        let move_keys: Vec<(String, String)> = self
            .session_ids
            .iter()
            .filter(|(k, _)| k.ends_with(&suffix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !move_keys.is_empty() {
            for (old_k, sid) in move_keys {
                self.session_ids.remove(&old_k);
                let prefix = &old_k[..old_k.len() - suffix.len()];
                self.session_ids.insert(format!("{prefix}::{to}"), sid);
            }
            self.save_sessions(host);
        }
    }

    /// Stops all agents and clears notebook-bound state (notebook closed).
    pub fn reset(&mut self, host: &mut dyn AgentHost) {
        let ids: Vec<String> = self.processes.keys().cloned().collect();
        for id in ids {
            self.shutdown_process(&id, host);
        }
        self.turns.clear();
        self.turn_places.clear();
        self.questions.clear();
        self.changes.clear();
        self.background.clear();
        self.chat_grants.clear();
        self.session_ids.clear();
        self.remote_turns.clear();
        self.checking.clear();
    }

    // ---- internal machinery ---------------------------------------------------------------------

    fn ensure_process(&mut self, cfg: &AgentConfig, host: &mut dyn ChatHost) -> Result<(), String> {
        if self.processes.contains_key(&cfg.id) {
            return Ok(());
        }
        let outbound: OutboundLines = Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink_buf = Rc::clone(&outbound);
        let mut client = Client::new(
            Box::new(move |bytes: &[u8]| {
                sink_buf.borrow_mut().push(bytes.to_vec());
            }),
            env!("CARGO_PKG_VERSION"),
        );
        client.set_clock(host.clock());

        if cfg.is_remote() {
            let Some(http) = host.http() else {
                return Err(tr!(
                    "brulion::shell::WorkspaceAgents",
                    "An AI agent on another computer cannot be reached from here: choose another partner for this conversation."
                ));
            };
            let base = normalize_remote_base(&cfg.url);
            if !base.is_valid() {
                return Err(tr!(
                    "brulion::shell::WorkspaceAgents",
                    "“%1” is no address of a computer: type it as the computer shows it (https://agent.example.com).",
                    cfg.url
                ));
            }
            client.set_extension_handler(true);
            let stream = RemoteStream::new(
                http,
                host.clock(),
                &base,
                &cfg.token,
                if cfg.remote_agent.is_empty() {
                    &cfg.id
                } else {
                    &cfg.remote_agent
                },
            );
            let mut features = vec![CODE_FEATURE.to_owned(), SCRATCH_FEATURE.to_owned()];
            if cfg.app_control || host.app_control_enabled() {
                features.push(APP_FEATURE.to_owned());
            }
            stream.set_features(&features);
            stream.start();
            self.processes.insert(
                cfg.id.clone(),
                RunningProcess {
                    config: cfg.clone(),
                    client,
                    process_id: None,
                    remote: Some(stream),
                    outbound,
                    tunnel_grants: HashMap::new(),
                },
            );
            return Ok(());
        }

        // Local stdio agent process.
        client.set_capabilities(Capabilities {
            files: true,
            terminals: true,
        });
        client.set_handler(true);
        client.set_extension_handler(true);

        let parts = split_command(&cfg.command);
        let Some(program) = parts.first() else {
            return Err(tr!(
                "brulion::shell::WorkspaceAgents",
                "The AI agent “%1” has no command: set it in Settings → AI → AI agents.",
                cfg.display_label()
            ));
        };
        let args = &parts[1..];
        let cwd = host.root().to_owned();
        let pid = host.spawn_agent(program, args, &cwd, &[]).map_err(|e| {
            tr!(
                "brulion::shell::WorkspaceAgents",
                "it could not be started (%1)",
                e
            )
        })?;
        self.by_process.insert(pid, cfg.id.clone());
        self.processes.insert(
            cfg.id.clone(),
            RunningProcess {
                config: cfg.clone(),
                client,
                process_id: Some(pid),
                remote: None,
                outbound,
                tunnel_grants: HashMap::new(),
            },
        );
        Ok(())
    }

    fn shutdown_process(&mut self, agent_id: &str, host: &mut dyn AgentHost) {
        self.last_turns.retain(|_, aid| aid != agent_id);
        let Some(mut proc) = self.processes.remove(agent_id) else {
            return;
        };
        if let Some(pid) = proc.process_id {
            self.by_process.remove(&pid);
            host.kill_agent(pid);
        }
        if let Some(ref stream) = proc.remote {
            stream.stop();
        }
        proc.client
            .closed(&tr!("brulion::shell::WorkspaceAgents", "it was stopped"));
    }

    fn flush_outbound(&mut self, agent_id: &str, host: &mut dyn AgentHost) {
        let Some(proc) = self.processes.get(agent_id) else {
            return;
        };
        let chunks: Vec<Vec<u8>> = proc.outbound.borrow_mut().drain(..).collect();
        for chunk in chunks {
            if let Some(pid) = proc.process_id {
                host.write_agent(pid, &chunk);
            } else if let Some(ref stream) = proc.remote {
                stream.write(&chunk);
            }
        }
    }

    fn drain_client_events(&mut self, agent_id: &str, host: &mut dyn ChatHost) {
        loop {
            let events = match self.processes.get_mut(agent_id) {
                Some(p) => p.client.take_events(),
                None => return,
            };
            if events.is_empty() {
                break;
            }
            for ev in events {
                self.handle_client_event(agent_id, ev, host);
            }
            self.flush_outbound(agent_id, host);
        }
    }

    fn handle_client_event(&mut self, agent_id: &str, ev: ClientEvent, host: &mut dyn ChatHost) {
        let display_name = self
            .processes
            .get(agent_id)
            .map(|p| p.config.display_label())
            .unwrap_or_else(|| agent_id.to_owned());

        match ev {
            ClientEvent::Progress {
                key,
                text,
                thoughts,
            } => {
                if key == CHECK_KEY {
                    return;
                }
                self.events.push(AgentEvent::Progress {
                    path: key,
                    text,
                    thoughts,
                });
            }
            ClientEvent::Status { key, text } => {
                if key == CHECK_KEY {
                    return;
                }
                self.events.push(AgentEvent::Status { path: key, text });
            }
            ClientEvent::ActivityChanged { key } => {
                if key == CHECK_KEY {
                    return;
                }
                self.record_tool_snapshots(agent_id, &key, host);
                self.events.push(AgentEvent::ActivityChanged { path: key });
            }
            ClientEvent::SessionChanged { key } => {
                if let Some(p) = self.processes.get(agent_id) {
                    let info = p.client.session(&key);
                    if !info.options.is_empty() {
                        self.cached_options
                            .insert(agent_id.to_owned(), info.options);
                    }
                }
                if key != CHECK_KEY {
                    self.events.push(AgentEvent::SessionChanged { path: key });
                }
            }
            ClientEvent::SessionStarted {
                key, session_id, ..
            } => {
                if key != CHECK_KEY && !session_id.is_empty() {
                    self.session_ids
                        .insert(format!("{agent_id}::{key}"), session_id);
                    self.save_sessions(host);
                }
            }
            ClientEvent::Opened { key } => {
                if key == CHECK_KEY && self.checking.remove(agent_id).is_some() {
                    let msg = if let Some(p) = self.processes.get_mut(agent_id) {
                        let mut said = Vec::new();
                        for o in &p.client.session(CHECK_KEY).options {
                            if !o.boolean && !o.current_name().is_empty() {
                                said.push(format!("{}: {}", o.name, o.current_name()));
                            }
                        }
                        let agent_ver =
                            format!("{} {}", p.client.agent_name(), p.client.agent_version())
                                .trim()
                                .to_owned();
                        let mut text = tr!(
                            "brulion::shell::WorkspaceAgents",
                            "%1 works (%2).",
                            display_name,
                            if agent_ver.is_empty() {
                                &display_name
                            } else {
                                &agent_ver
                            }
                        );
                        if !said.is_empty() {
                            text.push(' ');
                            text.push_str(&said.join(" · "));
                        }
                        p.client.forget(CHECK_KEY);
                        text
                    } else {
                        tr!(
                            "brulion::shell::WorkspaceAgents",
                            "%1 works (%2).",
                            display_name,
                            display_name
                        )
                    };
                    self.events.push(AgentEvent::Checked {
                        agent_id: agent_id.to_owned(),
                        ok: true,
                        message: msg,
                    });
                }
            }
            ClientEvent::PermissionAsked { key, permission } => {
                if key == CHECK_KEY {
                    if let Some(p) = self.processes.get_mut(agent_id) {
                        p.client.cancel(CHECK_KEY);
                    }
                    return;
                }
                for d in &permission.diffs {
                    if let Some(rel) = notebook_path(host.root(), &d.path) {
                        self.snapshot_note(&key, &rel, None, false, host);
                    }
                }
                let mode = self.approvals(&key, host);
                if let Some(opt_id) = auto_answer(&mode, &permission)
                    && self.turns.contains_key(&key)
                {
                    if let Some(p) = self.processes.get_mut(agent_id) {
                        p.client.answer(&key, &opt_id);
                    }
                    let subject = if permission.title.is_empty() {
                        display_name
                    } else {
                        permission.title
                    };
                    self.events.push(AgentEvent::AutoAnswered {
                        path: key,
                        summary: tr!(
                            "brulion::shell::WorkspaceAgents",
                            "Allowed by your approvals: %1",
                            subject
                        ),
                    });
                    return;
                }
                let q = permission_question(&display_name, &permission);
                self.questions.insert(key.clone(), q);
                self.events.push(AgentEvent::QuestionChanged { path: key });
            }
            ClientEvent::AuthRequired {
                key,
                methods,
                message,
            } => {
                self.handle_auth_required(agent_id, &key, &display_name, &methods, &message);
            }
            ClientEvent::Finished {
                key,
                text,
                stop_reason,
            } => {
                if key == CHECK_KEY {
                    return;
                }
                let own = self.own_turns.remove(&key);
                let mut answer = text;
                if answer.trim().is_empty() {
                    let tools = self.tools_for(agent_id, &key);
                    if !own || !tools.is_empty() {
                        let (steps, titles) = ended_tools(&tools);
                        answer = tools_answer(&steps, &titles);
                    }
                }
                self.turns.remove(&key);
                self.last_turns.insert(key.clone(), agent_id.to_owned());
                self.turn_places.remove(&key);
                if self.remote_turns.remove(&key).is_some() {
                    self.save_remote_turns(host);
                    self.events.push(AgentEvent::RemoteTurnsChanged);
                }
                if self.questions.remove(&key).is_some() {
                    self.events
                        .push(AgentEvent::QuestionChanged { path: key.clone() });
                }
                self.events.push(AgentEvent::Finished {
                    path: key,
                    text: answer,
                    stop_reason,
                });
            }
            ClientEvent::Failed { key, failure } => {
                let err_text = failure_text(&display_name, &failure);
                if key == CHECK_KEY {
                    if self.checking.remove(agent_id).is_some() {
                        self.events.push(AgentEvent::Checked {
                            agent_id: agent_id.to_owned(),
                            ok: false,
                            message: err_text,
                        });
                    }
                    return;
                }
                self.turns.remove(&key);
                self.last_turns.remove(&key);
                self.own_turns.remove(&key);
                self.turn_places.remove(&key);
                if self.remote_turns.remove(&key).is_some() {
                    self.save_remote_turns(host);
                    self.events.push(AgentEvent::RemoteTurnsChanged);
                }
                if self.questions.remove(&key).is_some() {
                    self.events
                        .push(AgentEvent::QuestionChanged { path: key.clone() });
                }
                self.events.push(AgentEvent::Failed {
                    path: key,
                    error: err_text,
                });
            }
            ClientEvent::OwnTurnStarted { key } => {
                if key == CHECK_KEY {
                    return;
                }
                self.turns.insert(key.clone(), agent_id.to_owned());
                self.last_turns.remove(&key);
                self.own_turns.insert(key.clone());
                self.events.push(AgentEvent::OwnTurnStarted { path: key });
            }
            ClientEvent::BackgroundChanged { key, count } => {
                if key == CHECK_KEY {
                    return;
                }
                if count == 0 {
                    self.background.remove(&key);
                } else {
                    self.background.insert(key.clone(), count);
                }
                self.events
                    .push(AgentEvent::BackgroundChanged { path: key, count });
            }
            ClientEvent::ExtensionNotified {
                key,
                method,
                params,
            } => {
                if method == brulion_acp::CHECKPOINT_METHOD
                    && let Some(cp) = read_checkpoint(&params)
                {
                    let target = if key.is_empty() {
                        self.processes
                            .get(agent_id)
                            .map(|p| p.client.key_of(&cp.session))
                            .unwrap_or_default()
                    } else {
                        key
                    };
                    if !target.is_empty() {
                        self.events.push(AgentEvent::CheckpointRecorded {
                            path: target,
                            turn_id: cp.turn,
                            checkpoint_id: cp.id,
                            at: cp.at,
                        });
                    }
                }
            }
            ClientEvent::Request {
                key,
                id,
                method,
                params,
            } => {
                self.handle_host_request(agent_id, &key, &id, &method, &params, host);
            }
            ClientEvent::ExtensionRequest { id, method, params } => {
                self.handle_extension_request(agent_id, &id, &method, &params, host);
            }
        }
    }

    fn handle_auth_required(
        &mut self,
        agent_id: &str,
        key: &str,
        display_name: &str,
        methods: &[AuthMethod],
        message: &str,
    ) {
        let Some(p) = self.processes.get_mut(agent_id) else {
            return;
        };
        let mut details = Vec::new();
        if !message.trim().is_empty() {
            details.push(message.trim().to_owned());
        }
        let mut options = Vec::new();
        let mut option_ids = Vec::new();
        let mut terminal_cmds = Vec::new();
        let program = split_command(&p.config.command);
        for m in methods {
            if m.terminal {
                let mut cmd = program.clone();
                cmd.extend(m.args.clone());
                terminal_cmds.push(cmd.join(" "));
                continue;
            }
            options.push(m.name.clone());
            option_ids.push(m.id.clone());
            if !m.description.is_empty() {
                details.push(format!("{}: {}", m.name, m.description));
            }
        }
        let or_sep = tr!("brulion::shell::WorkspaceAgents", " or ");
        let why = if p.config.is_remote() {
            if terminal_cmds.is_empty() {
                tr!(
                    "brulion::shell::WorkspaceAgents",
                    "%1 asks you to sign in on %2: sign in with its own program there, then try again.",
                    display_name,
                    p.config.host
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceAgents",
                    "%1 asks you to sign in on %2: run %3 in a terminal there (on NixOS: sudo brulion-acp login …), then try again.",
                    display_name,
                    p.config.host,
                    terminal_cmds.join(&or_sep)
                )
            }
        } else if terminal_cmds.is_empty() {
            tr!(
                "brulion::shell::WorkspaceAgents",
                "%1 asks you to sign in: sign in with its own program, then try again.",
                display_name
            )
        } else {
            tr!(
                "brulion::shell::WorkspaceAgents",
                "%1 asks you to sign in: run %2 in a terminal, then try again.",
                display_name,
                terminal_cmds.join(&or_sep)
            )
        };

        if key == CHECK_KEY {
            p.client.cancel(CHECK_KEY);
            self.checking.remove(agent_id);
            self.events.push(AgentEvent::Checked {
                agent_id: agent_id.to_owned(),
                ok: false,
                message: why,
            });
            return;
        }
        if options.is_empty() {
            p.client.cancel(key);
            self.turns.remove(key);
            self.events.push(AgentEvent::Failed {
                path: key.to_owned(),
                error: why,
            });
            return;
        }
        options.push(tr!("brulion::shell::WorkspaceAgents", "Cancel"));
        option_ids.push("__cancel__".to_owned());
        let q = AgentQuestion {
            title: tr!(
                "brulion::shell::WorkspaceAgents",
                "%1 asks you to sign in.",
                display_name
            ),
            details: details.join("\n\n"),
            options,
            option_ids,
            sign_in: true,
            ..AgentQuestion::default()
        };
        self.questions.insert(key.to_owned(), q);
        self.events.push(AgentEvent::QuestionChanged {
            path: key.to_owned(),
        });
    }

    fn handle_host_request(
        &mut self,
        agent_id: &str,
        key: &str,
        id: &Value,
        method: &str,
        params: &Object,
        host: &mut dyn ChatHost,
    ) {
        match method {
            "fs/read_text_file" => {
                let raw_path = params.value("path").to_qstring();
                let line = params.value("line").to_int();
                let limit = params.value("limit").to_int();
                let place = self.turn_places.get(key).cloned().unwrap_or_default();
                let content = if !place.is_empty() {
                    let abs = code_file(&place.folder, &raw_path);
                    if abs.is_empty() {
                        Err(format!("No such file: {raw_path}"))
                    } else {
                        host.read_disk_file(&abs)
                    }
                } else {
                    match notebook_path(host.root(), &raw_path) {
                        Some(rel) => host
                            .read(&rel)
                            .ok_or_else(|| format!("No such file: {rel}")),
                        None => Err(format!("Path is outside the notebook: {raw_path}")),
                    }
                };
                if let Some(p) = self.processes.get_mut(agent_id) {
                    match content {
                        Ok(text) => {
                            let mut res = Object::new();
                            res.insert("content", lines(&text, line, limit));
                            p.client.respond(id, &Value::Object(res));
                        }
                        Err(err) => {
                            p.client.respond_error(id, RESOURCE_NOT_FOUND, &err);
                        }
                    }
                }
            }
            "fs/write_text_file" => {
                let raw_path = params.value("path").to_qstring();
                let content = params.value("content").to_qstring();
                let place = self.turn_places.get(key).cloned().unwrap_or_default();
                let write_res = if !place.is_empty() {
                    let abs = code_file(&place.folder, &raw_path);
                    if abs.is_empty() {
                        Err("Empty path".to_owned())
                    } else {
                        self.snapshot_disk(key, &abs, host);
                        host.write_disk_file(&abs, &content)
                    }
                } else {
                    match notebook_path(host.root(), &raw_path) {
                        Some(rel) if to_lower(&rel) == to_lower(key) => {
                            Err("Cannot overwrite the conversation's own note".to_owned())
                        }
                        Some(rel) => {
                            self.snapshot_note(key, &rel, None, false, host);
                            let r = host.write(&rel, &content);
                            if r.is_ok() {
                                self.events
                                    .push(AgentEvent::NotesChanged { paths: vec![rel] });
                            }
                            r
                        }
                        None => Err(format!("Path is outside the notebook: {raw_path}")),
                    }
                };
                if let Some(p) = self.processes.get_mut(agent_id) {
                    match write_res {
                        Ok(()) => p.client.respond(id, &Value::Object(Object::new())),
                        Err(err) => p.client.respond_error(id, INVALID_PARAMS, &err),
                    }
                }
            }
            "terminal/create" => {
                let cmd = params.value("command").to_qstring();
                let args: Vec<String> = params
                    .value("args")
                    .items()
                    .iter()
                    .map(Value::to_qstring)
                    .collect();
                let place = self.turn_places.get(key).cloned().unwrap_or_default();
                let cwd = {
                    let given = params.value("cwd").to_qstring();
                    if !given.is_empty() {
                        given
                    } else if !place.is_empty() {
                        place.folder
                    } else {
                        host.root().to_owned()
                    }
                };
                let mut env = Vec::new();
                for item in params.value("env").items() {
                    let o = item.to_object();
                    let name = o.value("name").to_qstring();
                    if !name.is_empty() {
                        env.push((name, o.value("value").to_qstring()));
                    }
                }
                let limit = params
                    .value("outputByteLimit")
                    .to_integer_or(MAX_TOOL_OUTPUT_CHARS as i64);
                let created = host.terminal_create(&cmd, &args, &cwd, &env, limit);
                if let Some(p) = self.processes.get_mut(agent_id) {
                    match created {
                        Ok(term_id) => {
                            let mut res = Object::new();
                            res.insert("terminalId", term_id);
                            p.client.respond(id, &Value::Object(res));
                        }
                        Err(err) => p.client.respond_error(id, INVALID_PARAMS, &err),
                    }
                }
            }
            "terminal/output" => {
                let term_id = params.value("terminalId").to_qstring();
                let out = host.terminal_output(&term_id);
                if let Some(p) = self.processes.get_mut(agent_id) {
                    match out {
                        Some(o) => {
                            let mut res = Object::new();
                            res.insert("output", o.output);
                            res.insert("truncated", o.truncated);
                            if o.exit_code.is_some() || o.signal.is_some() {
                                let mut status = Object::new();
                                if let Some(c) = o.exit_code {
                                    status.insert("exitCode", c);
                                }
                                if let Some(s) = o.signal {
                                    status.insert("signal", s);
                                }
                                res.insert("exitStatus", status);
                            }
                            p.client.respond(id, &Value::Object(res));
                        }
                        None => {
                            p.client.respond_error(
                                id,
                                RESOURCE_NOT_FOUND,
                                &format!("Unknown terminal: {term_id}"),
                            );
                        }
                    }
                }
            }
            "terminal/wait_for_exit" => {
                let term_id = params.value("terminalId").to_qstring();
                let out = host.terminal_output(&term_id);
                if let Some(p) = self.processes.get_mut(agent_id) {
                    match out {
                        Some(o) => {
                            let mut res = Object::new();
                            if let Some(c) = o.exit_code {
                                res.insert("exitCode", c);
                            } else {
                                res.insert("exitCode", Value::Null);
                            }
                            if let Some(s) = o.signal {
                                res.insert("signal", s);
                            } else {
                                res.insert("signal", Value::Null);
                            }
                            p.client.respond(id, &Value::Object(res));
                        }
                        None => {
                            p.client.respond_error(
                                id,
                                RESOURCE_NOT_FOUND,
                                &format!("Unknown terminal: {term_id}"),
                            );
                        }
                    }
                }
            }
            "terminal/kill" => {
                let term_id = params.value("terminalId").to_qstring();
                let ok = host.terminal_kill(&term_id);
                if let Some(p) = self.processes.get_mut(agent_id) {
                    if ok {
                        p.client.respond(id, &Value::Object(Object::new()));
                    } else {
                        p.client.respond_error(
                            id,
                            RESOURCE_NOT_FOUND,
                            &format!("Unknown terminal: {term_id}"),
                        );
                    }
                }
            }
            "terminal/release" => {
                let term_id = params.value("terminalId").to_qstring();
                host.terminal_release(&term_id);
                if let Some(p) = self.processes.get_mut(agent_id) {
                    p.client.respond(id, &Value::Object(Object::new()));
                }
            }
            _ => {
                if let Some(p) = self.processes.get_mut(agent_id) {
                    p.client.respond_error(
                        id,
                        METHOD_NOT_FOUND,
                        &format!("Method not found: {method}"),
                    );
                }
            }
        }
    }

    fn handle_extension_request(
        &mut self,
        agent_id: &str,
        id: &Value,
        method: &str,
        params: &Object,
        host: &mut dyn ChatHost,
    ) {
        if method != APP_METHOD {
            if let Some(p) = self.processes.get_mut(agent_id) {
                p.client.respond_error(
                    id,
                    METHOD_NOT_FOUND,
                    &format!("Method not found: {method}"),
                );
            }
            return;
        }
        // Build a synthetic JSON-RPC request object to reuse `AppCall::from_message` validation.
        let mut msg = Object::new();
        msg.insert("jsonrpc", "2.0");
        msg.insert("id", id.clone());
        msg.insert("method", method);
        msg.insert("params", params.clone());
        let answer = match AppCall::from_message(&msg) {
            Err(why) => AppAnswer::failure("bad_params", &why, Object::new()),
            Ok(call) => {
                let grant = self
                    .processes
                    .get(agent_id)
                    .and_then(|p| p.tunnel_grants.get(&call.handle).cloned());
                match grant {
                    None => AppAnswer::failure(
                        "unauthorized",
                        "Unknown app-control session handle",
                        Object::new(),
                    ),
                    Some(g) => {
                        let allowed = (call.scope == APP_SCOPE_CONTROL && g.control)
                            || (call.scope == APP_SCOPE_CHAT && g.chat);
                        if !allowed {
                            AppAnswer::failure(
                                "unauthorized",
                                "This session does not have that scope",
                                Object::new(),
                            )
                        } else {
                            host.app_control_call(
                                &call.scope,
                                &call.method,
                                &call.params,
                                &g.conversation,
                            )
                        }
                    }
                }
            }
        };
        if let Some(p) = self.processes.get_mut(agent_id) {
            p.client.respond(id, &Value::Object(answer.to_json()));
        }
    }

    fn record_tool_snapshots(&mut self, agent_id: &str, path: &str, host: &dyn ChatHost) {
        let tools: Vec<ToolCall> = self
            .processes
            .get(agent_id)
            .and_then(|p| p.client.turn(path))
            .map(|t| t.tools.clone())
            .unwrap_or_default();
        for tool in &tools {
            if !matches!(tool.kind.as_str(), "edit" | "delete" | "move" | "execute") {
                continue;
            }
            let done = matches!(tool.status.as_str(), "completed" | "failed");
            for p in &tool.paths {
                if let Some(rel) = notebook_path(host.root(), p) {
                    let diff = tool
                        .diff
                        .as_ref()
                        .filter(|d| notebook_path(host.root(), &d.path).as_deref() == Some(&rel));
                    self.snapshot_note(path, &rel, diff, done, host);
                }
            }
        }
    }

    fn snapshot_note(
        &mut self,
        conv_path: &str,
        note_path: &str,
        diff: Option<&Diff>,
        done: bool,
        host: &dyn NotebookHost,
    ) {
        let list = self.changes.entry(conv_path.to_owned()).or_default();
        if list.len() >= MAX_TURN_CHANGES
            || list
                .iter()
                .any(|c| c.is_note && eq_ignoring_case(&c.path, note_path))
        {
            return;
        }
        let existed = host.exists(note_path);
        let current = if existed {
            host.read(note_path).unwrap_or_default()
        } else {
            String::new()
        };
        if current.len() > MAX_TURN_CHANGE_BYTES {
            list.push(FileChange {
                path: note_path.to_owned(),
                existed_before: existed,
                before: String::new(),
                known: false,
                is_note: true,
            });
        } else {
            let (before, known) = text_before(&current, diff, done);
            list.push(FileChange {
                path: note_path.to_owned(),
                existed_before: existed,
                before,
                known,
                is_note: true,
            });
        }
        self.events.push(AgentEvent::ChangesChanged {
            path: conv_path.to_owned(),
        });
    }

    fn snapshot_disk(&mut self, conv_path: &str, abs_path: &str, host: &dyn AgentHost) {
        let list = self.changes.entry(conv_path.to_owned()).or_default();
        if list.len() >= MAX_TURN_CHANGES || list.iter().any(|c| !c.is_note && c.path == abs_path) {
            return;
        }
        let existed = host.disk_file_exists(abs_path);
        let current = if existed {
            host.read_disk_file(abs_path).unwrap_or_default()
        } else {
            String::new()
        };
        let known = !existed || current.len() <= MAX_TURN_CHANGE_BYTES;
        list.push(FileChange {
            path: abs_path.to_owned(),
            existed_before: existed,
            before: if known { current } else { String::new() },
            known,
            is_note: false,
        });
        self.events.push(AgentEvent::ChangesChanged {
            path: conv_path.to_owned(),
        });
    }

    fn saved_option_values(
        &self,
        agent_id: &str,
        path: &str,
        host: &dyn NotebookHost,
    ) -> Option<BTreeMap<String, Value>> {
        let all = host.local_get(OPTIONS_KEY)?.to_object();
        let entry = all.value(&format!("{agent_id}::{path}")).to_object();
        if entry.is_empty() {
            return None;
        }
        let mut map = BTreeMap::new();
        for (k, v) in entry.iter() {
            map.insert(k.as_str().to_owned(), v.clone());
        }
        Some(map)
    }

    fn apply_recovery(
        &mut self,
        path: &str,
        turn: RemoteTurn,
        err: RemoteError,
        host: &mut dyn NotebookHost,
    ) {
        let Some(rec) = self.remote_turns.get(path).cloned() else {
            return;
        };
        let agent_name = self
            .find_agent(&rec.agent_id)
            .map(AgentConfig::display_label)
            .unwrap_or_else(|| rec.agent_id.clone());

        if err.failed() {
            if err.kind == RemoteErrorKind::Refused && err.status == 404 {
                self.remote_turns.remove(path);
                self.save_remote_turns(host);
                self.events.push(AgentEvent::RemoteTurnsChanged);
                self.events.push(AgentEvent::Failed {
                    path: path.to_owned(),
                    error: tr!(
                        "brulion::shell::WorkspaceAgents",
                        "The answer of %1 was lost: %2 does not know the turn (it was started again meanwhile, or Brulion was ended before the question was sent). Ask again.",
                        agent_name,
                        rec.host_name
                    ),
                });
            } else {
                self.events.push(AgentEvent::Failed {
                    path: path.to_owned(),
                    error: tr!(
                        "brulion::shell::WorkspaceAgents",
                        "The answer of %1 could not be fetched from %2: %3",
                        agent_name,
                        rec.host_name,
                        err.detail
                    ),
                });
            }
            return;
        }

        match turn.state {
            RemoteTurnState::Running => {
                if !turn.text.is_empty() {
                    self.events.push(AgentEvent::Progress {
                        path: path.to_owned(),
                        text: turn.text.clone(),
                        thoughts: String::new(),
                    });
                }
                if !turn.question.is_empty()
                    && let Some(perm) =
                        read_permission(&turn.question.request, &BTreeMap::new(), &BTreeMap::new())
                {
                    let mut q = permission_question(&agent_name, &perm);
                    q.remote_turn_id = rec.turn_id.clone();
                    q.remote_question_id = turn.question.id.clone();
                    self.questions.insert(path.to_owned(), q);
                    self.events.push(AgentEvent::QuestionChanged {
                        path: path.to_owned(),
                    });
                    self.events.push(AgentEvent::Status {
                        path: path.to_owned(),
                        text: tr!(
                            "brulion::shell::WorkspaceAgents",
                            "%1 on %2 waits for your answer…",
                            agent_name,
                            rec.host_name
                        ),
                    });
                } else if turn.asking {
                    self.events.push(AgentEvent::Status {
                        path: path.to_owned(),
                        text: tr!(
                            "brulion::shell::WorkspaceAgents",
                            "%1 is still working on %2 (a question it asked meanwhile is answered “cancelled”)…",
                            agent_name,
                            rec.host_name
                        ),
                    });
                } else {
                    self.events.push(AgentEvent::Status {
                        path: path.to_owned(),
                        text: tr!(
                            "brulion::shell::WorkspaceAgents",
                            "%1 is still working on %2…",
                            agent_name,
                            rec.host_name
                        ),
                    });
                }
            }
            RemoteTurnState::Done => {
                self.remote_turns.remove(path);
                self.save_remote_turns(host);
                self.events.push(AgentEvent::RemoteTurnsChanged);
                if self.questions.remove(path).is_some() {
                    self.events.push(AgentEvent::QuestionChanged {
                        path: path.to_owned(),
                    });
                }
                if !turn.checkpoint.is_empty() {
                    self.events.push(AgentEvent::CheckpointRecorded {
                        path: path.to_owned(),
                        turn_id: turn.id.clone(),
                        checkpoint_id: turn.checkpoint.clone(),
                        at: turn.checkpoint_at.clone(),
                    });
                }
                let mut answer = turn.text;
                if answer.trim().is_empty() {
                    let steps: Vec<ToolStep> = turn
                        .tools
                        .iter()
                        .map(|_| ToolStep::new("", "completed"))
                        .collect();
                    answer = tools_answer(&steps, &turn.tools);
                }
                self.events.push(AgentEvent::Finished {
                    path: path.to_owned(),
                    text: answer,
                    stop_reason: turn.stop_reason,
                });
            }
            RemoteTurnState::Failed => {
                self.remote_turns.remove(path);
                self.save_remote_turns(host);
                self.events.push(AgentEvent::RemoteTurnsChanged);
                if self.questions.remove(path).is_some() {
                    self.events.push(AgentEvent::QuestionChanged {
                        path: path.to_owned(),
                    });
                }
                let error = if turn.error.is_empty() {
                    tr!(
                        "brulion::shell::WorkspaceAgents",
                        "The AI agent “%1” stopped.",
                        agent_name
                    )
                } else {
                    tr!(
                        "brulion::shell::WorkspaceAgents",
                        "The AI agent “%1” stopped: %2.",
                        agent_name,
                        turn.error
                    )
                };
                self.events.push(AgentEvent::Failed {
                    path: path.to_owned(),
                    error,
                });
            }
        }
    }
}

fn mime_for_picture(path: &str) -> &'static str {
    match brulion_util::paths::extension(path).as_str() {
        ".png" => "image/png",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".gif" => "image/gif",
        ".webp" => "image/webp",
        ".bmp" => "image/bmp",
        ".svg" => "image/svg+xml",
        ".avif" => "image/avif",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn presets_include_antigravity_agy_acp() {
        let list = presets();
        let agy = list
            .iter()
            .find(|a| a.id == "antigravity")
            .expect("antigravity preset must exist");
        assert_eq!(agy.name, "Antigravity");
        assert_eq!(agy.command, "agy acp");
        assert!(agy.enabled);
    }
}
