//! Core AI chat controller (`src/app/shell/workspacechats.{h,cpp}`).
//!
//! Coordinates conversations in the notebook's `AI/` folder across all three backends:
//! - the built-in AI model (`brulion-ai` via [`crate::host::AiCompletionHost`]),
//! - external local and remote ACP agents ([`crate::agents::WorkspaceAgents`]), and
//! - extension-provided chat partners ([`crate::host::ExtensionHost`]).
//!
//! Manages live turns, queued/steered messages, held queues, rewind & undo-rewind, fork,
//! side chats (`/btw`), sub-conversation wake-parent notifications with hourly rate limits,
//! auto-archiving, unread tracking, per-conversation drafts & pictures, Code-mode threads &
//! git checkpoints, work logs, `@`/`[[` mentions, title regeneration, and live status snapshots
//! (`brulion_acp::RemoteChats`).
//!
//! Pure single-threaded state machine: all I/O and time come through [`ChatHost`]; signals are
//! returned as [`ChatEvent`]s via [`WorkspaceChats::take_events`].

use std::collections::{HashMap, HashSet};

use brulion_acp::{
    Command, MAX_LIVE_OPTIONS, MAX_LIVE_STEPS, MAX_LIVE_TEXT_CHARS, MAX_LIVE_THOUGHTS_CHARS,
    MAX_LIVE_TOOLS, MAX_LIVE_WAITING, MAX_OPTION_CHOICES, MAX_QUESTION_CHARS, MAX_QUESTION_OPTIONS,
    MAX_REMOTE_CHATS, MAX_REMOTE_PARTNERS, ModelRow, PlanEntry, RECENT_CHAT_MINUTES, RemoteChat,
    RemoteChatChoice, RemoteChatDetail, RemoteChatOption, RemoteChatPartner, RemoteChatQuestion,
    RemoteChatStep, RemoteChatTool, RemoteChats, SCRATCH_PROJECT, ToolCall, keep_end,
};
use brulion_ai::{Image as AiImage, Message as AiMessage, Reply as AiReply, Request as AiRequest};
use brulion_chat::{
    Flag, Mark, Role, Wake, WakeHeld, append_message, first_sent, folder, forked,
    history as chat_history, journal_entry, new_conversation, page_title as chat_page_title,
    parse as parse_chat, prompts as chat_prompts, quoted, set_field, set_flag, set_mark,
    set_partner as chat_set_partner, side_chat, split_title, truncated, wake_message,
    with_pictures,
};
use brulion_codefiles::threads_named;
use brulion_codethreads::reactivated;
use brulion_gitcli::is_valid_checkpoint_id;
use brulion_markdown::parse_frontmatter;
use brulion_qt::{eq_ignoring_case, left, number_f, simplified};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_util::paths::{
    dirname, extension, is_picture_path, page_title as path_page_title, sanitize_file_name,
    strip_markdown_extension, unique_path,
};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{is_letter_or_number, is_mark, is_space, to_lower};

use crate::agents::{
    AgentConfig, AgentEvent, AgentOptionRow, AgentQuestion, CodePlace, FileChange, UndoReport,
    WorkspaceAgents, is_agent,
};
use crate::host::{ChatHost, ChatNotification, NotebookHost, PageSummary, PartnerInfo};
use crate::lineage::{ChatLineage, MAX_DEPTH, MAX_RUNNING_CHILDREN, is_conversation_path};
use crate::schedules::{ChatSchedules, LaunchResult, ScheduleEvent, ScheduleRunner};
use crate::titles::{RenameOutcome, TitleEvent, TitleRegenerator};
use crate::tools::{ended_tools, tools_answer};

/// Approximate character budget sent to networked AI models.
pub const NETWORK_BUDGET: i64 = 120_000;
/// Approximate character budget sent to on-device local models.
pub const DEVICE_BUDGET: i64 = 12_000;
/// Maximum automatic wake-parent messages per parent conversation per rolling hour.
pub const MAX_WAKES_PER_HOUR: usize = 10;
/// Maximum git checkpoints retained per Code thread.
pub const MAX_CHECKPOINTS: usize = 200;
/// Maximum work-log entries retained per conversation.
pub const MAX_WORK_LOG_ENTRIES: usize = 50;
/// Maximum tool calls stored per work-log entry.
pub const MAX_WORK_LOG_CALLS: usize = 60;
/// Maximum output characters retained per work-log tool call.
pub const MAX_WORK_LOG_OUTPUT: usize = 1000;
/// Maximum combined diff length (old + new) kept per work-log tool call.
pub const MAX_WORK_LOG_DIFF: usize = 8000;
/// Default character count kept in [`thoughts_tail`].
pub const THOUGHTS_TAIL_CHARS: usize = 180;
/// Default sliding window (ms) for [`tokens_per_second`].
pub const TOKENS_WINDOW_MS: i64 = 2000;

const DEFAULT_PARTNER_KEY: &str = "chat.defaultPartner";
const DRAFTS_KEY: &str = "chat.drafts";
const WORK_LOG_KEY: &str = "chat.workLog";
const CHECKPOINTS_KEY: &str = "chat.checkpoints";
const UNREAD_KEY: &str = "chat.unread";
const AUTO_ARCHIVE_KEY: &str = "chat.autoArchiveDays";
const NOTIFY_MODE_KEY: &str = "chat.notifyMode";
const SCHEDULES_KEY: &str = "chat.schedules";

/// Notification policy for completed/asking/failed turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotifyMode {
    /// Never send turn notifications.
    Off,
    /// Notify only when the conversation is not currently shown (default).
    #[default]
    Background,
    /// Always notify on completion/questions/errors.
    Always,
}

impl NotifyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            NotifyMode::Off => "off",
            NotifyMode::Background => "background",
            NotifyMode::Always => "always",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "off" => NotifyMode::Off,
            "always" => NotifyMode::Always,
            _ => NotifyMode::Background,
        }
    }
}

/// Live state of one conversation's turn (`ChatTurn` in C++).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChatTurn {
    pub path: String,
    pub running: bool,
    pub queued: bool,
    pub status: String,
    pub partial: String,
    pub settled: String,
    pub tail: String,
    pub thoughts: String,
    pub all_thoughts: String,
    pub speed: String,
    pub failure: String,
    pub tools: Vec<ToolCall>,
    pub plan: Vec<PlanEntry>,
    pub started_at_ms: Option<u64>,
    pub samples: Vec<(i64, i32)>,
}

impl ChatTurn {
    /// Updates partial text, thoughts, and speed; splits `partial` into `(settled, tail)`.
    pub fn set_partial(&mut self, text: &str, thoughts: &str, speed: &str) -> bool {
        let tail_thoughts = thoughts_tail(thoughts, THOUGHTS_TAIL_CHARS);
        let all_thoughts = thoughts.trim().to_owned();
        if text == self.partial
            && tail_thoughts == self.thoughts
            && all_thoughts == self.all_thoughts
            && speed == self.speed
        {
            return false;
        }
        let new_text = text != self.partial;
        self.partial = text.to_owned();
        self.thoughts = tail_thoughts;
        self.all_thoughts = all_thoughts;
        self.speed = speed.to_owned();
        if new_text {
            let (settled, rest) = split_written(text);
            self.settled = settled;
            self.tail = rest;
        }
        true
    }

    /// Clears partial streaming buffers.
    pub fn clear_partial(&mut self) {
        self.samples.clear();
        self.set_partial("", "", "");
    }

    /// Number of completed or failed tool calls in this turn.
    pub fn done_count(&self) -> usize {
        self.tools
            .iter()
            .filter(|t| t.status == "completed" || t.status == "failed")
            .count()
    }
}

/// A message waiting in a conversation's queue (sent after the current turn ends).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WaitingMessage {
    pub text: String,
    pub pictures: Vec<String>,
    /// True when added automatically by a waking sub-conversation.
    pub is_wake: bool,
}

/// Unsent composer draft for a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Draft {
    pub text: String,
    pub pictures: Vec<String>,
}

/// A git checkpoint recorded before a Code-thread turn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CheckpointRow {
    /// 1-based user message index before which the checkpoint was taken.
    pub message: usize,
    /// Git checkpoint id (`brulion-gitcli`).
    pub id: String,
    /// Turn id (`brulion/turn`), if known.
    pub turn_id: String,
    /// ISO 8601 timestamp or empty.
    pub at: String,
}

/// A page-mention suggestion returned by [`WorkspaceChats::mentions`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageMention {
    pub path: String,
    pub title: String,
    /// Byte offset where the `@` or `[[` mention begins.
    pub start: usize,
    /// Byte offset of the caret where the mention ends.
    pub end: usize,
}

/// A `#thread` mention suggestion returned by [`WorkspaceChats::hash_mentions`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HashMention {
    pub path: String,
    pub name: String,
}

/// Snapshot kept for one-step `undo_rewind`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RewindSnapshot {
    path: String,
    content: String,
}

/// Recently ended conversation record (kept for [`RECENT_CHAT_MINUTES`] in [`WorkspaceChats::own_chats`]).
#[derive(Debug, Clone, PartialEq, Eq)]
struct EndedChat {
    path: String,
    ended_at_utc_ms: i64,
    ended_iso: String,
}

/// Events emitted by [`WorkspaceChats`] (replacing Qt signals).
#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    TurnChanged { path: String },
    RunningChanged,
    PartnersChanged,
    DefaultPartnerChanged,
    QueueChanged { path: String },
    QuestionChanged { path: String },
    UnreadChanged,
    ConversationChanged { path: String },
    ConversationRemoved { path: String },
    ConversationRenamed { from: String, to: String },
    WorkLogChanged { path: String },
    CheckpointsChanged { path: String },
    Title(TitleEvent),
    Schedule(ScheduleEvent),
    Agent(AgentEvent),
    Message { text: String, kind: String },
}

#[derive(Debug, Clone)]
enum ActiveBackend {
    BuiltinAi { handle: u64 },
    Agent { partner: String },
    Extension { handle: u64, partner: String },
}

// ---- pure helpers -------------------------------------------------------------------------------

/// Computes streaming token rate (tokens/second) over a sliding `window_ms` window.
///
/// Each sample is `(elapsed_ms, cumulative_tokens)`.
pub fn tokens_per_second(samples: &[(i64, i32)], window_ms: i64) -> f64 {
    let Some(&(last_ms, last_tokens)) = samples.last() else {
        return 0.0;
    };
    let mut from = samples.len() - 1;
    while from > 0 && last_ms - samples[from - 1].0 <= window_ms {
        from -= 1;
    }
    let (first_ms, first_tokens) = samples[from];
    if last_ms - first_ms >= window_ms / 2 && last_tokens > first_tokens {
        return 1000.0 * f64::from(last_tokens - first_tokens) / (last_ms - first_ms) as f64;
    }
    if last_ms > 0 {
        1000.0 * f64::from(last_tokens) / last_ms as f64
    } else {
        0.0
    }
}

/// Keeps the last `chars` UTF-16 units of `thoughts`, starting on a word boundary when one
/// exists in the first half, prefixed with `"…"` when trimmed.
pub fn thoughts_tail(thoughts: &str, chars: usize) -> String {
    let text = thoughts.trim();
    if chars == 0 {
        return if text.is_empty() {
            String::new()
        } else {
            "…".to_owned()
        };
    }
    let total = utf16_len(text);
    if total <= chars {
        return text.to_owned();
    }
    // Find byte offset corresponding to `total - chars` UTF-16 units.
    let target_units = total - chars;
    let mut units = 0usize;
    let mut from = 0usize;
    for (byte, c) in text.char_indices() {
        if units >= target_units {
            from = byte;
            break;
        }
        units += c.len_utf16();
        from = byte + c.len_utf8();
    }
    // Advance to the next space if it falls in the first half of the kept tail.
    if let Some(rel_space) = text[from..].find(' ') {
        let space_pos = from + rel_space;
        if utf16_len(&text[space_pos + 1..]) > chars / 2 {
            from = space_pos + 1;
        }
    }
    format!("…{}", text[from..].trim())
}

/// Splits streaming Markdown into `(settled, rest)` at the last top-level block boundary
/// (a non-indented line after a blank line, outside any open ```` ``` ```` or `~~~` fence).
pub fn split_written(markdown: &str) -> (String, String) {
    let mut cut: Option<usize> = None;
    let mut blank = false;
    let mut fence_char: Option<u8> = None;
    let mut fence_len = 0usize;

    let mut at = 0usize;
    while at < markdown.len() {
        let end = markdown[at..].find('\n').map_or(markdown.len(), |i| at + i);
        let line = &markdown[at..end];
        let trimmed = line.trim();

        let indent = line.bytes().take(4).take_while(|&b| b == b' ').count();
        let rest = &line[indent..];
        let first_byte = rest.as_bytes().first().copied();
        let run = match first_byte {
            Some(marker @ (b'`' | b'~')) => rest.bytes().take_while(|&b| b == marker).count(),
            _ => 0,
        };
        let is_fence = indent < 4 && run >= 3;

        if fence_char.is_none() {
            if blank && at > 0 && !line.is_empty() && !line.chars().next().is_some_and(is_space) {
                cut = Some(at);
            }
            if is_fence {
                fence_char = first_byte;
                fence_len = run;
            }
        } else if is_fence
            && first_byte == fence_char
            && run >= fence_len
            && rest[run..].trim().is_empty()
        {
            fence_char = None;
            fence_len = 0;
        }

        blank = trimmed.is_empty();
        at = if end < markdown.len() { end + 1 } else { end };
    }

    let Some(cut) = cut.filter(|&c| c > 0) else {
        return (String::new(), markdown.to_owned());
    };
    let settled = markdown[..cut].trim_end_matches(is_space).to_owned();
    (settled, markdown[cut..].to_owned())
}

/// Detects an in-progress `[[page` or `@page` mention ending at byte offset `caret` in `text`.
///
/// Returns `Some((start_byte, query))`, or `None` if the caret is not inside a mention.
/// `![[` embeds are ignored.
pub fn mention_at(text: &str, caret: usize) -> Option<(usize, String)> {
    if caret > text.len() || !text.is_char_boundary(caret) {
        return None;
    }
    let prefix = &text[..caret];
    // Collect `(byte_pos, char)` for backward scanning (safe on UTF-8).
    let chars: Vec<(usize, char)> = prefix.char_indices().collect();

    // Check `[[...`
    if chars.len() >= 2 {
        let mut i = chars.len() - 1;
        while i >= 1 {
            let c = chars[i].1;
            if c == ']' || c == '\n' || (c == '[' && chars[i - 1].1 != '[') {
                break;
            }
            if c == '[' && chars[i - 1].1 == '[' {
                if i >= 2 && chars[i - 2].1 == '!' {
                    break; // embed `![[`
                }
                let start_byte = chars[i - 1].0;
                let query_start = chars[i].0 + '['.len_utf8();
                return Some((start_byte, text[query_start..caret].to_owned()));
            }
            i -= 1;
        }
    }

    // Check `@word` at start of text, after whitespace, or after `(`.
    let mut at = chars.len();
    while at > 0 {
        let c = chars[at - 1].1;
        if !(is_letter_or_number(c) || c == '-' || c == '_' || c == '/' || c == '.' || is_mark(c)) {
            break;
        }
        at -= 1;
    }
    if at > 0
        && chars[at - 1].1 == '@'
        && (at == 1 || is_space(chars[at - 2].1) || chars[at - 2].1 == '(')
    {
        let start_byte = chars[at - 1].0;
        let query_start = chars[at - 1].0 + '@'.len_utf8();
        return Some((start_byte, text[query_start..caret].to_owned()));
    }
    None
}

/// Replaces the mention at `caret` in `text` with `[[title]] `. Returns `None` if there is no
/// mention or `title` is blank.
pub fn with_mention(text: &str, caret: usize, title: &str) -> Option<String> {
    let (start, _) = mention_at(text, caret)?;
    let t = title.trim();
    if t.is_empty() {
        return None;
    }
    Some(format!("{}[[{t}]] {}", &text[..start], &text[caret..]))
}

/// New byte caret position after [`with_mention`] inserts `[[title]] `.
pub fn mention_end(text: &str, caret: usize, title: &str) -> usize {
    match mention_at(text, caret) {
        Some((start, _)) => start + title.trim().len() + 5,
        None => caret,
    }
}

/// Whether `text` is a `/btw` side-chat command (case-insensitive, followed by end or whitespace).
pub fn is_aside(text: &str) -> bool {
    let t = text.trim();
    if t.len() < 4 || !t.is_char_boundary(4) {
        return false;
    }
    t[..4].eq_ignore_ascii_case("/btw")
        && (t.len() == 4 || t[4..].chars().next().is_some_and(is_space))
}

/// Extracts the question body after `/btw` (`""` if not an aside or empty).
pub fn aside_question(text: &str) -> String {
    if is_aside(text) {
        text.trim()[4..].trim().to_owned()
    } else {
        String::new()
    }
}

/// Builds a bounded JSON work-log entry for message `number` (matching C++ `workLogEntry`).
pub fn work_log_entry(
    number: usize,
    seconds: i64,
    tools: &[ToolCall],
    plan: &[PlanEntry],
) -> Object {
    let start = tools.len().saturating_sub(MAX_WORK_LOG_CALLS);
    let mut calls = Vec::new();
    for t in &tools[start..] {
        let mut call = Object::new();
        let title = if t.title.is_empty() {
            &t.kind
        } else {
            &t.title
        };
        call.insert("title", left(title, 500));
        call.insert("kind", left(&t.kind, 40));
        call.insert("status", left(&t.status, 20));
        if !t.output.is_empty() {
            let out = last_part(&t.output, MAX_WORK_LOG_OUTPUT);
            call.insert("output", out);
        }
        if !t.paths.is_empty() {
            let paths: Vec<Value> = t
                .paths
                .iter()
                .take(20)
                .map(|p| Value::from(left(p, 1000)))
                .collect();
            call.insert("paths", Value::Array(paths));
        }
        if let Some(ref d) = t.diff
            && !d.path.is_empty()
            && utf16_len(&d.old_text) + utf16_len(&d.new_text) <= MAX_WORK_LOG_DIFF
        {
            call.insert("diffPath", left(&d.path, 1000));
            call.insert("diffOld", d.old_text.as_str());
            call.insert("diffNew", d.new_text.as_str());
        }
        calls.push(Value::Object(call));
    }

    let steps: Vec<Value> = plan
        .iter()
        .take(50)
        .map(|p| {
            let mut step = Object::new();
            step.insert("content", left(&p.content, 500));
            step.insert("status", left(&p.status, 20));
            Value::Object(step)
        })
        .collect();

    let mut entry = Object::new();
    entry.insert("n", number as i64);
    entry.insert("seconds", seconds);
    entry.insert("tools", Value::Array(calls));
    entry.insert("plan", Value::Array(steps));
    entry
}

fn last_part(text: &str, limit: usize) -> String {
    let total = utf16_len(text);
    if total <= limit {
        return text.to_owned();
    }
    let skip = total - limit;
    let mut units = 0usize;
    let mut from = 0usize;
    for (byte, c) in text.char_indices() {
        if units >= skip {
            from = byte;
            break;
        }
        units += c.len_utf16();
        from = byte + c.len_utf8();
    }
    format!("…{}", &text[from..])
}

/// Extracts a frontmatter field (case-insensitive) from raw note content.
fn frontmatter_field(content: &str, key: &str) -> String {
    let fm = parse_frontmatter(content);
    for (k, v) in &fm.data {
        if eq_ignoring_case(k, key) {
            return v.to_qstring().trim().to_owned();
        }
    }
    String::new()
}

fn strip_wikilink(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s = s[1..s.len() - 1].trim();
    }
    if let Some(open) = s.find("[[")
        && let Some(close) = s[open + 2..].find("]]")
    {
        s = &s[open + 2..open + 2 + close];
    }
    if let Some(pipe) = s.find('|') {
        s = &s[..pipe];
    }
    s.trim().to_owned()
}

fn format_iso_utc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|ts| ts.to_string())
        .unwrap_or_default()
}

// ---- WorkspaceChats -----------------------------------------------------------------------------

/// Central UI-free controller for Brulion's AI conversations, Code threads, queues, lineage,
/// schedules, title regeneration, and agents.
#[derive(Debug)]
pub struct WorkspaceChats {
    agents: WorkspaceAgents,
    lineage: ChatLineage,
    schedules: ChatSchedules,
    titles: TitleRegenerator,

    /// path -> live turn state
    turns: HashMap<String, ChatTurn>,
    /// path -> active backend running its turn
    active: HashMap<String, ActiveBackend>,
    /// built-in AI request handle -> path
    ai_handles: HashMap<u64, String>,
    /// extension request handle -> path
    ext_handles: HashMap<u64, String>,
    /// extension questions: path -> AgentQuestion
    ext_questions: HashMap<String, AgentQuestion>,
    /// path -> queued messages waiting for the current turn to end
    queues: HashMap<String, Vec<WaitingMessage>>,
    /// paths whose queue is held after a stop/failure (resumed by `resume_queue`)
    held_queues: HashSet<String>,
    /// paths whose queue is held specifically for a wake-rate-limit / archived parent
    held_for_wake: HashSet<String>,
    /// conversations currently visible to the user (suppresses background notifications)
    shown: HashSet<String>,
    /// child path -> true if its turn completion should wake its parent
    wakes: HashMap<String, bool>,
    /// lower(parent_path) -> timestamps (monotonic ms) of wakes in the last hour
    wake_times: HashMap<String, Vec<u64>>,
    /// unread conversation paths (lower-cased)
    unread: HashSet<String>,
    /// per-conversation unsent drafts (lower-cased key)
    drafts: HashMap<String, Draft>,
    /// last removed conversation path (for navigation fallback)
    last_removed: String,
    /// one-step rewind undo snapshot
    rewind_snapshot: Option<RewindSnapshot>,
    /// recently ended turns (for `own_chats` remote mirror)
    ended: Vec<EndedChat>,
    /// monotonic revision for `own_chats`
    live_revision: i64,
    /// default partner persisted per notebook
    default_partner: String,
    /// auto-archive threshold in days (`0` = off)
    auto_archive_days: i32,
    /// notification policy
    notify_mode: NotifyMode,

    events: Vec<ChatEvent>,
}

impl Default for WorkspaceChats {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkspaceChats {
    /// Creates a fresh controller.
    pub fn new() -> Self {
        Self {
            agents: WorkspaceAgents::new(),
            lineage: ChatLineage::new(),
            schedules: ChatSchedules::new(),
            titles: TitleRegenerator::new(),
            turns: HashMap::new(),
            active: HashMap::new(),
            ai_handles: HashMap::new(),
            ext_handles: HashMap::new(),
            ext_questions: HashMap::new(),
            queues: HashMap::new(),
            held_queues: HashSet::new(),
            held_for_wake: HashSet::new(),
            shown: HashSet::new(),
            wakes: HashMap::new(),
            wake_times: HashMap::new(),
            unread: HashSet::new(),
            drafts: HashMap::new(),
            last_removed: String::new(),
            rewind_snapshot: None,
            ended: Vec::new(),
            live_revision: 1,
            default_partner: String::new(),
            auto_archive_days: 0,
            notify_mode: NotifyMode::Background,
            events: Vec::new(),
        }
    }

    pub fn agents(&self) -> &WorkspaceAgents {
        &self.agents
    }

    pub fn agents_mut(&mut self) -> &mut WorkspaceAgents {
        &mut self.agents
    }

    pub fn lineage(&self) -> &ChatLineage {
        &self.lineage
    }

    pub fn lineage_mut(&mut self) -> &mut ChatLineage {
        &mut self.lineage
    }

    pub fn schedules(&self) -> &ChatSchedules {
        &self.schedules
    }

    pub fn schedules_mut(&mut self) -> &mut ChatSchedules {
        &mut self.schedules
    }

    pub fn titles(&self) -> &TitleRegenerator {
        &self.titles
    }

    /// Drains all emitted events (including nested title, schedule, and agent events).
    pub fn take_events(&mut self) -> Vec<ChatEvent> {
        let mut out = std::mem::take(&mut self.events);
        for ev in self.titles.take_events() {
            out.push(ChatEvent::Title(ev));
        }
        for ev in self.schedules.take_events() {
            out.push(ChatEvent::Schedule(ev));
        }
        for ev in self.agents.take_events() {
            out.push(ChatEvent::Agent(ev));
        }
        out
    }

    /// Loads device-local state (default partner, drafts, unread, schedules, agent sessions,
    /// auto-archive, notification mode) from `host`.
    pub fn load_local_state(&mut self, host: &dyn NotebookHost) {
        self.default_partner = host
            .local_get(DEFAULT_PARTNER_KEY)
            .map(|v| v.to_qstring())
            .unwrap_or_default();
        self.auto_archive_days = host
            .local_get(AUTO_ARCHIVE_KEY)
            .map(|v| v.to_int())
            .unwrap_or(0)
            .max(0);
        self.notify_mode = host
            .local_get(NOTIFY_MODE_KEY)
            .map(|v| NotifyMode::parse(&v.to_qstring()))
            .unwrap_or(NotifyMode::Background);

        self.unread.clear();
        if let Some(val) = host.local_get(UNREAD_KEY) {
            for item in val.items() {
                let p = item.to_qstring();
                if !p.is_empty() {
                    self.unread.insert(to_lower(&p));
                }
            }
        }

        self.drafts.clear();
        if let Some(val) = host.local_get(DRAFTS_KEY) {
            for (k, v) in val.to_object().iter() {
                let o = v.to_object();
                let d = Draft {
                    text: o.value("text").to_qstring(),
                    pictures: o
                        .value("pictures")
                        .items()
                        .iter()
                        .map(Value::to_qstring)
                        .collect(),
                };
                if !d.text.is_empty() || !d.pictures.is_empty() {
                    self.drafts.insert(k.as_str().to_owned(), d);
                }
            }
        }

        if let Some(val) = host.local_get(SCHEDULES_KEY) {
            let bytes = val.to_qstring().into_bytes();
            self.schedules.load(&bytes);
        } else {
            self.schedules.load(b"[]");
        }
        self.agents.load_local_state(host);
    }

    /// Persists the current schedules into the host's device-local store.
    pub fn save_schedules(&self, host: &mut dyn NotebookHost) {
        let json = String::from_utf8(self.schedules.serialize()).unwrap_or_else(|_| "[]".into());
        host.local_set(SCHEDULES_KEY, Value::from(json));
    }

    /// Runs any due scheduled conversations at `host.now()`.
    pub fn run_due_schedules(&mut self, host: &mut dyn ChatHost) -> usize {
        let now = host.now();
        let mut schedules = std::mem::take(&mut self.schedules);
        let ran = {
            let mut runner = ChatsScheduleRunner { chats: self, host };
            schedules.run_due(&now, &mut runner)
        };
        self.schedules = schedules;
        if ran > 0 {
            self.save_schedules(host);
        }
        ran
    }

    /// Immediately runs a single schedule by `id`.
    pub fn run_schedule_now(&mut self, id: &str, host: &mut dyn ChatHost) -> String {
        let now = host.now();
        let mut schedules = std::mem::take(&mut self.schedules);
        let path = {
            let mut runner = ChatsScheduleRunner { chats: self, host };
            schedules.run_now(id, &now, &mut runner)
        };
        self.schedules = schedules;
        self.save_schedules(host);
        path
    }

    /// Replaces the configured ACP agents.
    pub fn set_agents(&mut self, agents: Vec<AgentConfig>, host: &mut dyn ChatHost) {
        self.agents.set_agents(agents, host);
        self.bump_live();
        self.events.push(ChatEvent::PartnersChanged);
    }

    // ---- partners -------------------------------------------------------------------------------

    /// Lists all available chat partners: built-in AI (if usable), enabled ACP agents, and extensions.
    pub fn partners(&self, host: &dyn ChatHost) -> Vec<PartnerInfo> {
        let mut out = Vec::new();
        if host.ai_usable() {
            out.push(PartnerInfo {
                id: String::new(),
                name: host.ai_partner_name(),
                subtitle: host.ai_model_description(),
                is_agent: false,
                is_remote: false,
                available: true,
            });
        }
        out.extend(self.agents.partners(host.supports_local_agents()));
        out.extend(host.extension_partners());
        out
    }

    /// Lists only ACP agent partners.
    pub fn agent_partners(&self, host: &dyn ChatHost) -> Vec<PartnerInfo> {
        self.agents.partners(host.supports_local_agents())
    }

    /// Human-readable label for a partner id.
    pub fn partner_label(&self, partner: &str, host: &dyn ChatHost) -> String {
        if partner.is_empty() {
            return host.ai_partner_name();
        }
        if is_agent(partner) {
            return self.agents.label(partner);
        }
        for ext in host.extension_partners() {
            if ext.id == partner {
                return ext.name;
            }
        }
        partner.to_owned()
    }

    /// Reads the partner id from a conversation's frontmatter (`""` for built-in AI).
    pub fn partner_of(&self, path: &str, host: &dyn NotebookHost) -> String {
        let Some(content) = host.read(path) else {
            return String::new();
        };
        parse_chat(&content).partner
    }

    /// Updates a conversation's `partner:` frontmatter field.
    pub fn set_partner(&mut self, path: &str, partner: &str, host: &mut dyn NotebookHost) -> bool {
        let Some(content) = host.read(path) else {
            return false;
        };
        let updated = chat_set_partner(&content, partner);
        if host.write(path, &updated).is_err() {
            return false;
        }
        self.bump_live();
        self.events.push(ChatEvent::ConversationChanged {
            path: path.to_owned(),
        });
        true
    }

    /// Default partner for new conversations (`""` means built-in assistant).
    pub fn default_partner(&self) -> &str {
        &self.default_partner
    }

    /// Sets and persists the default partner for new conversations.
    pub fn set_default_partner(&mut self, partner: &str, host: &mut dyn NotebookHost) {
        let trimmed = partner.trim().to_owned();
        if self.default_partner == trimmed {
            return;
        }
        self.default_partner = trimmed.clone();
        host.local_set(DEFAULT_PARTNER_KEY, Value::from(trimmed));
        self.events.push(ChatEvent::DefaultPartnerChanged);
    }

    /// Picks the default partner for a new Code thread in `project_id`.
    pub fn thread_partner(&self, project_id: &str, host: &dyn ChatHost) -> String {
        let place = self.place_for_project(project_id, host);
        let preferred = host
            .project(project_id)
            .map(|p| p.partner)
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| self.default_partner.clone());
        self.agents
            .thread_partner_for(&place, &preferred, host.supports_local_agents())
    }

    // ---- sending & starting conversations -------------------------------------------------------

    /// Sends `question` to `path` (or creates a new conversation in `AI/` when `path` is empty).
    ///
    /// Returns the conversation path on success, or `Err(reason)` if nothing could be sent.
    #[allow(clippy::too_many_arguments)]
    pub fn send(
        &mut self,
        path: &str,
        question: &str,
        page: &str,
        pictures: &[String],
        partner_override: &str,
        parent: &str,
        host: &mut dyn ChatHost,
    ) -> Result<String, String> {
        let trimmed = question.trim();
        let body = if pictures.is_empty() {
            trimmed.to_owned()
        } else {
            let refs: Vec<&str> = pictures.iter().map(String::as_str).collect();
            with_pictures(trimmed, &refs)
        };
        if body.is_empty() {
            return Err(tr!(
                "brulion::shell::WorkspaceChats",
                "There is no question to answer: write one."
            ));
        }

        // If `path` is already running, queue the message instead of overlapping turns.
        if !path.is_empty() && self.is_running(path) {
            self.enqueue(path, trimmed, pictures, false);
            return Ok(path.to_owned());
        }

        let now = host.now();
        let lang = host.language().to_owned();
        let conv_path = if path.is_empty() {
            let chosen_partner = if !partner_override.is_empty() {
                partner_override.to_owned()
            } else {
                self.effective_default_partner(host)
            };
            if chosen_partner.is_empty() && !host.ai_usable() {
                return Err(tr!(
                    "brulion::shell::WorkspaceChats",
                    "The AI assistant is off: switch it on in Settings → AI."
                ));
            }
            let title = chat_page_title(trimmed, now.date(), &lang);
            let candidate = format!("{title}.md");
            let created_path = unique_path(&candidate, |p| host.exists(p));
            let content = new_conversation(
                &body,
                page,
                &lang,
                Some(now.datetime),
                &chosen_partner,
                parent,
            );
            host.create(&created_path, &content).map_err(|_| {
                tr!(
                    "brulion::shell::WorkspaceChats",
                    "The conversation could not be saved."
                )
            })?;
            let _ = host.append_journal_entry(
                now.date(),
                &journal_entry(strip_markdown_extension(&created_path)),
            );
            self.lineage.invalidate();
            created_path
        } else {
            let mut content = host.read(path).ok_or_else(|| {
                tr!(
                    "brulion::shell::WorkspaceChats",
                    "The conversation could not be saved."
                )
            })?;
            if !partner_override.is_empty() {
                content = chat_set_partner(&content, partner_override);
            }
            // Reactivate settled/snoozed Code threads when a new user message arrives.
            content = reactivated(&content);
            content = append_message(&content, Role::User, &body, Some(now.datetime), &lang);
            host.write(path, &content).map_err(|_| {
                tr!(
                    "brulion::shell::WorkspaceChats",
                    "The conversation could not be saved."
                )
            })?;
            path.to_owned()
        };

        self.start_turn(&conv_path, host)?;
        Ok(conv_path)
    }

    /// Starts a new Code-mode thread for `project_id` (or `SCRATCH_PROJECT` when empty).
    #[allow(clippy::too_many_arguments)]
    pub fn start_thread(
        &mut self,
        project_id: &str,
        question: &str,
        partner: &str,
        create_worktree: bool,
        branch_override: &str,
        worktree_override: &str,
        pictures: &[String],
        host: &mut dyn ChatHost,
    ) -> Result<String, String> {
        let trimmed = question.trim();
        let body = if pictures.is_empty() {
            trimmed.to_owned()
        } else {
            let refs: Vec<&str> = pictures.iter().map(String::as_str).collect();
            with_pictures(trimmed, &refs)
        };
        if body.is_empty() {
            return Err(tr!(
                "brulion::shell::WorkspaceChats",
                "There is no question to answer: write one."
            ));
        }

        let is_scratch = project_id.is_empty() || project_id == SCRATCH_PROJECT;
        let project = if is_scratch {
            None
        } else {
            let Some(p) = host.project(project_id) else {
                return Err(tr!(
                    "brulion::shell::WorkspaceChats",
                    "No such project on this device: add its folder in Code mode."
                ));
            };
            Some(p)
        };

        let chosen_partner = if !partner.is_empty() {
            partner.to_owned()
        } else {
            let pid = if is_scratch {
                SCRATCH_PROJECT
            } else {
                project_id
            };
            self.thread_partner(pid, host)
        };
        if !is_agent(&chosen_partner) {
            if project.as_ref().is_some_and(|p| p.remote) {
                return Err(tr!(
                    "brulion::shell::WorkspaceChats",
                    "No AI agent of the computer that has this project is paired with this device: pair one in Settings → AI → AI agents."
                ));
            }
            return Err(tr!(
                "brulion::shell::WorkspaceChats",
                "A thread is answered by an AI agent such as Claude Code or Codex: add one in Settings → AI → AI agents."
            ));
        }

        let now = host.now();
        let lang = host.language().to_owned();
        let title = chat_page_title(trimmed, now.date(), &lang);
        let candidate = format!("{title}.md");
        let path = unique_path(&candidate, |p| host.exists(p));
        let mut content =
            new_conversation(&body, "", &lang, Some(now.datetime), &chosen_partner, "");

        let proj_key = if is_scratch {
            SCRATCH_PROJECT
        } else {
            project_id
        };
        content = set_field(&content, "project", proj_key);

        if is_scratch {
            let thread_slug = brulion_acp::project_slug(path_page_title(&path));
            let _ = host.scratch_folder(&thread_slug);
            content = set_field(&content, "thread", &thread_slug);
        } else if !worktree_override.is_empty() {
            content = set_field(&content, "worktree", worktree_override);
            if !branch_override.is_empty() {
                content = set_field(&content, "branch", branch_override);
            }
        } else if create_worktree {
            let created = host.create_worktree(project_id, path_page_title(&path))?;
            content = set_field(&content, "worktree", &created.folder);
            if !created.branch.is_empty() {
                content = set_field(&content, "branch", &created.branch);
            }
        } else if !branch_override.is_empty() {
            content = set_field(&content, "branch", branch_override);
        }

        host.create(&path, &content).map_err(|_| {
            tr!(
                "brulion::shell::WorkspaceChats",
                "The conversation could not be saved."
            )
        })?;
        self.lineage.invalidate();
        self.start_turn(&path, host)?;
        Ok(path)
    }

    /// Retries the last user turn of `path` (clears any previous failure and re-runs).
    pub fn retry(&mut self, path: &str, host: &mut dyn ChatHost) -> Result<(), String> {
        if path.is_empty() || !host.exists(path) || self.is_running(path) {
            return Err("Cannot retry right now".to_owned());
        }
        self.dismiss_failure(path);
        self.start_turn(path, host)
    }

    /// Stops a running turn on `path`, holding any queued messages so the user can resume them.
    pub fn stop(&mut self, path: &str, host: &mut dyn ChatHost) {
        let Some(backend) = self.active.remove(path) else {
            return;
        };
        match backend {
            ActiveBackend::BuiltinAi { handle } => {
                self.ai_handles.remove(&handle);
                host.ai_cancel(handle);
            }
            ActiveBackend::Agent { .. } => {
                self.agents.stop(path, host);
            }
            ActiveBackend::Extension { handle, .. } => {
                self.ext_handles.remove(&handle);
                self.ext_questions.remove(path);
                host.extension_stop(path);
            }
        }

        if let Some(turn) = self.turns.get_mut(path) {
            turn.running = false;
            turn.queued = false;
            turn.status.clear();
            turn.clear_partial();
        }
        if self.queues.get(path).is_some_and(|q| !q.is_empty()) {
            self.held_queues.insert(path.to_owned());
            self.events.push(ChatEvent::QueueChanged {
                path: path.to_owned(),
            });
        }
        self.record_ended(path, host);
        self.bump_live();
        self.events.push(ChatEvent::TurnChanged {
            path: path.to_owned(),
        });
        self.events.push(ChatEvent::RunningChanged);

        // Notify parent if this was a waking sub-conversation.
        self.maybe_wake_parent(path, Wake::Stopped, "", host);
    }

    /// Stops every running conversation.
    pub fn stop_all(&mut self, host: &mut dyn ChatHost) {
        let paths: Vec<String> = self.active.keys().cloned().collect();
        for p in paths {
            self.stop(&p, host);
        }
    }

    /// Clears the failure text of `path`.
    pub fn dismiss_failure(&mut self, path: &str) {
        let cleared = if let Some(turn) = self.turns.get_mut(path)
            && !turn.failure.is_empty()
        {
            turn.failure.clear();
            true
        } else {
            false
        };
        if cleared {
            self.bump_live();
            self.events.push(ChatEvent::TurnChanged {
                path: path.to_owned(),
            });
        }
    }

    // ---- backend callbacks & ticking ------------------------------------------------------------

    /// Feeds streaming partial text/thoughts from the built-in AI backend.
    pub fn on_ai_partial(
        &mut self,
        handle: u64,
        text: &str,
        thoughts: &str,
        tokens: i32,
        host: &dyn NotebookHost,
    ) {
        let Some(path) = self.ai_handles.get(&handle).cloned() else {
            return;
        };
        let changed = if let Some(turn) = self.turns.get_mut(&path) {
            let elapsed = turn
                .started_at_ms
                .map(|s| host.monotonic_ms().saturating_sub(s) as i64)
                .unwrap_or(0);
            if tokens > 0 {
                turn.samples.push((elapsed, tokens));
            }
            let rate = tokens_per_second(&turn.samples, TOKENS_WINDOW_MS);
            let speed = if rate > 0.0 {
                tr!(
                    "brulion::shell::WorkspaceChats",
                    "%1 tok/s",
                    number_f(rate, 1)
                )
            } else {
                String::new()
            };
            turn.set_partial(text, thoughts, &speed)
        } else {
            false
        };
        if changed {
            self.bump_live();
            self.events.push(ChatEvent::TurnChanged { path });
        }
    }

    /// Delivers the final reply of a built-in AI handle (chat turn or title regeneration).
    pub fn on_ai_finished(&mut self, handle: u64, reply: &AiReply, host: &mut dyn ChatHost) {
        if self.titles.owns_handle(handle) {
            let mut titles = std::mem::take(&mut self.titles);
            let _ = titles.on_reply(handle, reply, |path, new_title| {
                if !host.exists(path) {
                    return RenameOutcome::Missing;
                }
                match self.rename(path, new_title, host) {
                    None => RenameOutcome::Conflict,
                    Some(new_path) if new_path == path => RenameOutcome::Unchanged,
                    Some(new_path) => RenameOutcome::Renamed(new_path),
                }
            });
            self.titles = titles;
            for ev in self.titles.take_events() {
                self.events.push(ChatEvent::Title(ev));
            }
            return;
        }

        let Some(path) = self.ai_handles.remove(&handle) else {
            return;
        };
        self.active.remove(&path);
        if reply.ok {
            self.finish_turn(&path, &reply.text, host);
        } else {
            self.fail_turn(&path, &reply.error, host);
        }
    }

    /// Feeds streaming progress from an extension partner.
    pub fn on_extension_progress(&mut self, handle: u64, text: &str, status: &str) {
        let Some(path) = self.ext_handles.get(&handle).cloned() else {
            return;
        };
        let changed = if let Some(turn) = self.turns.get_mut(&path) {
            let changed = turn.set_partial(text, "", "") || turn.status != status;
            turn.status = status.to_owned();
            changed
        } else {
            false
        };
        if changed {
            self.bump_live();
            self.events.push(ChatEvent::TurnChanged { path });
        }
    }

    /// Records a question asked by an extension partner.
    pub fn on_extension_question(
        &mut self,
        handle: u64,
        title: &str,
        details: &str,
        options: Vec<String>,
        host: &mut dyn ChatHost,
    ) {
        let Some(path) = self.ext_handles.get(&handle).cloned() else {
            return;
        };
        let q = AgentQuestion {
            title: title.to_owned(),
            details: details.to_owned(),
            option_ids: options.clone(),
            options,
            ..AgentQuestion::default()
        };
        self.ext_questions.insert(path.clone(), q);
        self.bump_live();
        self.events
            .push(ChatEvent::QuestionChanged { path: path.clone() });
        self.notify_if_needed(&path, "asking", title, host);
        self.maybe_wake_parent(&path, Wake::Asking, title, host);
    }

    /// Delivers the final reply from an extension partner.
    pub fn on_extension_finished(
        &mut self,
        handle: u64,
        ok: bool,
        text_or_error: &str,
        host: &mut dyn ChatHost,
    ) {
        let Some(path) = self.ext_handles.remove(&handle) else {
            return;
        };
        self.active.remove(&path);
        self.ext_questions.remove(&path);
        if ok {
            self.finish_turn(&path, text_or_error, host);
        } else {
            self.fail_turn(&path, text_or_error, host);
        }
    }

    /// Feeds raw stdout bytes from a local ACP agent process and reconciles emitted agent events.
    pub fn on_agent_output(&mut self, process_id: u64, bytes: &[u8], host: &mut dyn ChatHost) {
        self.agents.on_process_output(process_id, bytes, host);
        self.reconcile_agent_events(host);
    }

    /// Handles a local ACP agent process exiting and reconciles emitted agent events.
    pub fn on_agent_exit(
        &mut self,
        process_id: u64,
        exit_code: Option<i32>,
        crashed: bool,
        host: &mut dyn ChatHost,
    ) {
        self.agents
            .on_process_exit(process_id, exit_code, crashed, host);
        self.reconcile_agent_events(host);
    }

    /// Drives agent timers, remote streams, and reconciles resulting events.
    pub fn tick(&mut self, host: &mut dyn ChatHost) {
        self.agents.tick(host);
        self.reconcile_agent_events(host);
        self.prune_ended(host.now_utc_ms());
    }

    /// Earliest monotonic timestamp when [`Self::tick`] needs to run next.
    pub fn next_timer_ms(&self) -> Option<u64> {
        self.agents.next_timer_ms()
    }

    // ---- inspection & turn state ----------------------------------------------------------------

    /// Returns the live [`ChatTurn`] for `path`, if any.
    pub fn turn(&self, path: &str) -> Option<&ChatTurn> {
        self.turns.get(path)
    }

    /// Whether `path` currently has a running turn.
    pub fn is_running(&self, path: &str) -> bool {
        self.active.contains_key(path)
    }

    /// Whether `path` is queued behind another local-model turn.
    pub fn is_queued(&self, path: &str) -> bool {
        self.turns.get(path).is_some_and(|t| t.queued)
    }

    /// State string for `path`: `"asking"`, `"running"`, `"queued"`, `"failed"`, or `"idle"`.
    pub fn state_of(&self, path: &str) -> &'static str {
        if self.asking(path) {
            "asking"
        } else if self.is_running(path) {
            "running"
        } else if self.is_queued(path) {
            "queued"
        } else if !self.failure_of(path).is_empty() {
            "failed"
        } else {
            "idle"
        }
    }

    /// Number of currently running turns across all conversations.
    pub fn running_count(&self) -> usize {
        self.active.len()
    }

    /// Lists all conversations with running turns.
    pub fn running_paths(&self) -> Vec<String> {
        self.active.keys().cloned().collect()
    }

    /// Marks `path` as visible (or hidden) in the UI to manage unread & notification suppression.
    pub fn set_showing(&mut self, path: &str, visible: bool, host: &mut dyn NotebookHost) {
        if path.is_empty() {
            return;
        }
        let key = to_lower(path);
        if visible {
            self.shown.insert(key.clone());
            if self.unread.remove(&key) {
                self.save_unread(host);
                self.events.push(ChatEvent::UnreadChanged);
            }
        } else {
            self.shown.remove(&key);
        }
    }

    /// Whether `path` is currently displayed to the user.
    pub fn is_shown(&self, path: &str) -> bool {
        !path.is_empty() && self.shown.contains(&to_lower(path))
    }

    /// Failure message of `path`, or `""` if none.
    pub fn failure_of(&self, path: &str) -> &str {
        self.turns
            .get(path)
            .map(|t| t.failure.as_str())
            .unwrap_or("")
    }

    /// Whether `path` is marked unread.
    pub fn is_unread(&self, path: &str) -> bool {
        !path.is_empty() && self.unread.contains(&to_lower(path))
    }

    /// Marks or clears `path`'s unread state.
    pub fn mark_unread(&mut self, path: &str, unread: bool, host: &mut dyn NotebookHost) {
        if path.is_empty() {
            return;
        }
        let key = to_lower(path);
        let changed = if unread {
            self.unread.insert(key)
        } else {
            self.unread.remove(&key)
        };
        if changed {
            self.save_unread(host);
            self.events.push(ChatEvent::UnreadChanged);
        }
    }

    /// Current notification mode.
    pub fn notify_mode(&self) -> NotifyMode {
        self.notify_mode
    }

    /// Sets and persists the notification mode.
    pub fn set_notify_mode(&mut self, mode: NotifyMode, host: &mut dyn NotebookHost) {
        self.notify_mode = mode;
        host.local_set(NOTIFY_MODE_KEY, Value::from(mode.as_str()));
    }

    // ---- questions, options, approvals, undo ----------------------------------------------------

    /// Whether `path` currently has a pending agent or extension question.
    pub fn asking(&self, path: &str) -> bool {
        self.agents.question(path).is_some() || self.ext_questions.contains_key(path)
    }

    /// Pending question for `path` (agent or extension).
    pub fn question(&self, path: &str) -> Option<&AgentQuestion> {
        self.agents
            .question(path)
            .or_else(|| self.ext_questions.get(path))
    }

    /// Answers a pending question on `path`.
    pub fn answer(&mut self, path: &str, option: &str, host: &mut dyn ChatHost) -> bool {
        if self.ext_questions.contains_key(path) {
            if host.extension_answer(path, option) {
                self.ext_questions.remove(path);
                self.bump_live();
                self.events.push(ChatEvent::QuestionChanged {
                    path: path.to_owned(),
                });
                return true;
            }
            return false;
        }
        let ok = self.agents.answer(path, option, host);
        self.reconcile_agent_events(host);
        ok
    }

    /// Saves a pending plan (from a plan-approval question) as a new notebook note.
    pub fn save_plan(&self, path: &str, host: &mut dyn NotebookHost) -> Option<String> {
        let q = self.question(path)?;
        if q.plan.trim().is_empty() {
            return None;
        }
        let conv_name = self.name_of(path);
        let note_title = tr!("brulion::shell::WorkspaceChats", "Plan – %1", conv_name);
        let candidate = format!("{}.md", sanitize_file_name(&note_title));
        let dest = unique_path(&candidate, |p| host.exists(p));
        let link = format!("[[{}]]", strip_markdown_extension(path));
        let header = tr!(
            "brulion::shell::WorkspaceChats",
            "From the conversation %1",
            link
        );
        let body = format!("{header}\n\n{}\n", q.plan.trim());
        host.create(&dest, &body).ok()?;
        Some(dest)
    }

    /// Session options for `path`.
    pub fn agent_options(&self, path: &str, host: &dyn NotebookHost) -> Vec<AgentOptionRow> {
        let partner = self.partner_of(path, host);
        self.agents.options(path, &partner)
    }

    /// Sets an agent session option for `path`.
    pub fn set_agent_option(
        &mut self,
        path: &str,
        option_id: &str,
        value: Value,
        host: &mut dyn ChatHost,
    ) -> bool {
        let partner = self.partner_of(path, host);
        let ok = self
            .agents
            .set_option(path, &partner, option_id, value, host);
        self.reconcile_agent_events(host);
        if ok {
            self.bump_live();
        }
        ok
    }

    /// Model picker display name and grouped rows for `path`.
    pub fn agent_model_picker(
        &self,
        path: &str,
        query: &str,
        toggled: &[String],
        host: &dyn NotebookHost,
    ) -> (String, Vec<ModelRow>) {
        let partner = self.partner_of(path, host);
        self.agents.model_picker(path, &partner, query, toggled)
    }

    /// Slash commands offered by the agent of `path` (plus `/btw` for side chats).
    pub fn agent_commands(&self, path: &str, host: &dyn NotebookHost) -> Vec<Command> {
        let partner = self.partner_of(path, host);
        let mut cmds = self.agents.commands(path, &partner);
        cmds.push(Command {
            name: "btw".to_owned(),
            description: tr!(
                "brulion::shell::WorkspaceChats",
                "Ask a side question: answered beside this conversation, not in it"
            ),
            hint: tr!("brulion::shell::WorkspaceChats", "question"),
        });
        cmds
    }

    /// Formatted usage text for `path`.
    pub fn agent_usage(&self, path: &str, host: &dyn NotebookHost) -> String {
        let partner = self.partner_of(path, host);
        self.agents.usage(path, &partner)
    }

    pub fn approvals(&self, path: &str, host: &dyn NotebookHost) -> String {
        self.agents.approvals(path, host)
    }

    pub fn set_approvals(&mut self, path: &str, mode: &str, host: &mut dyn NotebookHost) {
        self.agents.set_approvals(path, mode, host);
    }

    pub fn changes(&self, path: &str) -> &[FileChange] {
        self.agents.changes(path)
    }

    pub fn changed_files(&self, path: &str) -> Vec<String> {
        self.agents.changed_files(path)
    }

    pub fn undo_changes(&mut self, path: &str, host: &mut dyn ChatHost) -> UndoReport {
        let report = self.agents.undo_changes(path, host);
        self.reconcile_agent_events(host);
        report
    }

    pub fn forget_changes(&mut self, path: &str) {
        self.agents.forget_changes(path);
    }

    // ---- message queue & steering ---------------------------------------------------------------

    /// Messages queued behind the active turn of `path`.
    pub fn queued(&self, path: &str) -> &[WaitingMessage] {
        self.queues.get(path).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Whether `path`'s queue is currently held (paused after stop/failure or wake hold).
    pub fn queue_held(&self, path: &str) -> bool {
        self.held_queues.contains(path)
    }

    /// Whether `path`'s queue is held specifically due to wake rate-limiting or archive state.
    pub fn held_for_wake(&self, path: &str) -> bool {
        self.held_for_wake.contains(path)
    }

    /// Appends a message to `path`'s queue (to be sent when the current turn finishes).
    pub fn queue(&mut self, path: &str, text: &str, pictures: &[String]) -> bool {
        if path.is_empty() || (text.trim().is_empty() && pictures.is_empty()) {
            return false;
        }
        self.enqueue(path, text.trim(), pictures, false);
        true
    }

    /// Removes the queued message at `index` from `path`.
    pub fn unqueue(&mut self, path: &str, index: usize) -> Option<WaitingMessage> {
        let list = self.queues.get_mut(path)?;
        if index >= list.len() {
            return None;
        }
        let removed = list.remove(index);
        if list.is_empty() {
            self.queues.remove(path);
            self.held_queues.remove(path);
            self.held_for_wake.remove(path);
        }
        self.bump_live();
        self.events.push(ChatEvent::QueueChanged {
            path: path.to_owned(),
        });
        Some(removed)
    }

    /// Resumes a held queue on `path` and dispatches its first waiting message if idle.
    pub fn resume_queue(&mut self, path: &str, host: &mut dyn ChatHost) -> bool {
        let was_held = self.held_queues.remove(path);
        self.held_for_wake.remove(path);
        if !self.is_running(path) && self.queues.get(path).is_some_and(|q| !q.is_empty()) {
            self.dispatch_next_queued(path, host);
            return true;
        }
        if was_held {
            self.bump_live();
            self.events.push(ChatEvent::QueueChanged {
                path: path.to_owned(),
            });
        }
        was_held
    }

    /// Steers a running conversation: puts `(text, pictures)` at the front of the queue, stops the
    /// current turn, and immediately sends the new message.
    pub fn steer(
        &mut self,
        path: &str,
        text: &str,
        pictures: &[String],
        host: &mut dyn ChatHost,
    ) -> Result<String, String> {
        if path.is_empty() {
            return Err("No conversation path".to_owned());
        }
        let trimmed = text.trim();
        if trimmed.is_empty() && pictures.is_empty() {
            return Err(tr!(
                "brulion::shell::WorkspaceChats",
                "There is no question to answer: write one."
            ));
        }
        if self.is_running(path) {
            self.stop(path, host);
        }
        // Unhold so the steered message runs right now; keep any previously queued messages after it.
        self.held_queues.remove(path);
        self.held_for_wake.remove(path);
        self.send(path, trimmed, "", pictures, "", "", host)
    }

    // ---- conversation management: name, rename, remove, pin, archive, flag ----------------------

    /// Display name of a conversation path (without folder, date prefix, or `.md`).
    pub fn name_of(&self, path: &str) -> String {
        let title = path_page_title(path);
        let (_, name) = split_title(title);
        if name.is_empty() {
            title.to_owned()
        } else {
            name
        }
    }

    /// Renames `path` to `new_title` (preserving its date prefix if it had one).
    ///
    /// Returns `Some(new_path)` on success, `Some(path)` if unchanged, or `None` if a different
    /// conversation already has that name.
    pub fn rename(
        &mut self,
        path: &str,
        new_title: &str,
        host: &mut dyn ChatHost,
    ) -> Option<String> {
        if path.is_empty() || !host.exists(path) {
            return None;
        }
        let clean = sanitize_file_name(new_title.trim());
        if clean.is_empty() || clean == "Untitled" {
            return None;
        }
        let old_title = path_page_title(path);
        let (date_prefix, _) = split_title(old_title);
        let base = if date_prefix.is_empty() {
            clean
        } else {
            format!("{date_prefix} {clean}")
        };
        let dir = dirname(path);
        let target = if dir.is_empty() {
            format!("{base}.md")
        } else {
            format!("{dir}/{base}.md")
        };
        if eq_ignoring_case(path, &target) {
            return Some(path.to_owned());
        }
        if host.exists(&target) {
            return None;
        }
        host.rename(path, &target).ok()?;
        self.on_path_renamed(path, &target, host);
        Some(target)
    }

    /// Deletes a conversation (stopping any active turn first).
    pub fn remove(&mut self, path: &str, host: &mut dyn ChatHost) -> bool {
        if path.is_empty() || !host.exists(path) {
            return false;
        }
        if self.is_running(path) {
            self.stop(path, host);
        }
        if host.remove(path).is_err() {
            return false;
        }
        self.last_removed = path.to_owned();
        self.on_path_removed(path, host);
        true
    }

    /// Last removed conversation path.
    pub fn last_removed(&self) -> &str {
        &self.last_removed
    }

    /// Pins or unpins a conversation in frontmatter.
    pub fn set_pinned(&mut self, path: &str, pinned: bool, host: &mut dyn NotebookHost) -> bool {
        let Some(content) = host.read(path) else {
            return false;
        };
        let updated = set_mark(&content, Mark::Pinned, pinned, host.language());
        if host.write(path, &updated).is_err() {
            return false;
        }
        self.events.push(ChatEvent::ConversationChanged {
            path: path.to_owned(),
        });
        true
    }

    /// Archives or unarchives a conversation in frontmatter.
    pub fn set_archived(
        &mut self,
        path: &str,
        archived: bool,
        host: &mut dyn NotebookHost,
    ) -> bool {
        let Some(content) = host.read(path) else {
            return false;
        };
        let updated = set_mark(&content, Mark::Archived, archived, host.language());
        if host.write(path, &updated).is_err() {
            return false;
        }
        self.events.push(ChatEvent::ConversationChanged {
            path: path.to_owned(),
        });
        true
    }

    /// Sets a message's reported/hidden flag (1-based message number).
    pub fn set_flag(
        &mut self,
        path: &str,
        number: i32,
        flag: Flag,
        host: &mut dyn NotebookHost,
    ) -> bool {
        let Some(content) = host.read(path) else {
            return false;
        };
        let updated = set_flag(&content, number, flag, host.language());
        if host.write(path, &updated).is_err() {
            return false;
        }
        self.events.push(ChatEvent::ConversationChanged {
            path: path.to_owned(),
        });
        true
    }

    // ---- rewind, fork, quote, prompts, drafts, pictures -----------------------------------------

    /// User prompts in `path`, newest first (for composer up-arrow history).
    pub fn prompts(&self, path: &str, host: &dyn NotebookHost) -> Vec<String> {
        host.read(path)
            .map(|c| chat_prompts(&parse_chat(&c)))
            .unwrap_or_default()
    }

    /// Rewinds `path` by removing messages from `from_index` (0-based) onward.
    ///
    /// Returns the removed user message text (for putting back into the composer), saving a
    /// one-step undo snapshot.
    pub fn rewind(
        &mut self,
        path: &str,
        from_index: usize,
        host: &mut dyn ChatHost,
    ) -> Option<String> {
        let content = host.read(path)?;
        let conv = parse_chat(&content);
        let msg = conv.messages.get(from_index)?;
        if self.is_running(path) {
            self.stop(path, host);
        }
        let restored_text = msg.text.clone();
        let cut = truncated(&content, from_index);
        self.rewind_snapshot = Some(RewindSnapshot {
            path: path.to_owned(),
            content,
        });
        host.write(path, &cut).ok()?;
        self.events.push(ChatEvent::ConversationChanged {
            path: path.to_owned(),
        });
        Some(restored_text)
    }

    /// Undoes the most recent [`Self::rewind`] if it matches `path`.
    pub fn undo_rewind(&mut self, path: &str, host: &mut dyn NotebookHost) -> bool {
        if self
            .rewind_snapshot
            .as_ref()
            .is_none_or(|snap| !eq_ignoring_case(&snap.path, path))
        {
            return false;
        }
        let Some(snap) = self.rewind_snapshot.take() else {
            return false;
        };
        if host.write(&snap.path, &snap.content).is_err() {
            return false;
        }
        self.events
            .push(ChatEvent::ConversationChanged { path: snap.path });
        true
    }

    /// Forks `path` up to message index `up_to` (inclusive) into a new conversation page.
    pub fn fork(
        &mut self,
        path: &str,
        up_to: usize,
        host: &mut dyn NotebookHost,
    ) -> Option<String> {
        let content = host.read(path)?;
        let forked_content = forked(&content, up_to, path);
        if forked_content.is_empty() {
            return None;
        }
        let now = host.now();
        let base_name = self.name_of(path);
        let candidate = format!(
            "{}/{:04}-{:02}-{:02} {}.md",
            folder(),
            now.date().year(),
            now.date().month(),
            now.date().day(),
            sanitize_file_name(&base_name),
        );
        let dest = unique_path(&candidate, |p| host.exists(p));
        host.create(&dest, &forked_content).ok()?;
        self.lineage.invalidate();
        Some(dest)
    }

    /// Source conversation link of a forked page (`""` if not a fork).
    pub fn forked_from(&self, path: &str, host: &dyn NotebookHost) -> String {
        let Some(content) = host.read(path) else {
            return String::new();
        };
        let target = strip_wikilink(&frontmatter_field(&content, "fork"));
        if target.is_empty() {
            String::new()
        } else {
            self.lineage.resolve_parent(&target, host)
        }
    }

    /// Formats a message as a Markdown blockquote for replying.
    pub fn quote(markdown: &str) -> String {
        quoted(markdown)
    }

    /// Gets the saved composer draft for `path`.
    pub fn draft(&self, path: &str) -> Draft {
        self.drafts
            .get(&to_lower(path))
            .cloned()
            .unwrap_or_default()
    }

    /// Saves or clears the composer draft for `path`.
    pub fn set_draft(
        &mut self,
        path: &str,
        text: &str,
        pictures: Vec<String>,
        host: &mut dyn NotebookHost,
    ) {
        let key = to_lower(path);
        if text.is_empty() && pictures.is_empty() {
            self.drafts.remove(&key);
        } else {
            self.drafts.insert(
                key,
                Draft {
                    text: text.to_owned(),
                    pictures,
                },
            );
        }
        let mut obj = Object::new();
        for (k, d) in &self.drafts {
            let mut item = Object::new();
            item.insert("text", d.text.as_str());
            let pics: Vec<Value> = d.pictures.iter().map(|p| Value::from(p.as_str())).collect();
            item.insert("pictures", Value::Array(pics));
            obj.insert(k.as_str(), item);
        }
        host.local_set(DRAFTS_KEY, Value::Object(obj));
    }

    /// Stores raw picture bytes in the notebook's `assets/` folder and returns its vault path.
    pub fn add_picture(
        &self,
        name: &str,
        bytes: &[u8],
        host: &mut dyn NotebookHost,
    ) -> Result<String, String> {
        let base = sanitize_file_name(name);
        let ext = extension(&base);
        let file_name = if is_picture_path(&base) {
            base
        } else if ext.is_empty() {
            format!("{base}.png")
        } else {
            return Err(tr!(
                "brulion::shell::WorkspaceChats",
                "The photo could not be stored in the notebook."
            ));
        };
        let candidate = format!("assets/{file_name}");
        let dest = unique_path(&candidate, |p| host.exists(p));
        host.write_binary(&dest, bytes).map_err(|_| {
            tr!(
                "brulion::shell::WorkspaceChats",
                "The photo could not be stored in the notebook."
            )
        })?;
        Ok(dest)
    }

    // ---- mentions & side chats (/btw) -----------------------------------------------------------

    /// Suggests notebook pages matching the `@` or `[[` mention at `caret` in `text`.
    pub fn mentions(
        &self,
        current_path: &str,
        text: &str,
        caret: usize,
        limit: usize,
        host: &dyn NotebookHost,
    ) -> Vec<PageMention> {
        let Some((start, query)) = mention_at(text, caret) else {
            return Vec::new();
        };
        let q = to_lower(&query);
        let mut out = Vec::new();
        for PageSummary {
            path,
            title,
            encrypted,
        } in host.pages()
        {
            if encrypted || eq_ignoring_case(&path, current_path) {
                continue;
            }
            if !q.is_empty() && !to_lower(&title).contains(&q) && !to_lower(&path).contains(&q) {
                continue;
            }
            out.push(PageMention {
                path,
                title,
                start,
                end: caret,
            });
            if out.len() >= limit {
                break;
            }
        }
        out
    }

    /// Starts a `/btw` side chat beside `path` and sends `question` to it.
    pub fn ask_aside(
        &mut self,
        path: &str,
        question: &str,
        pictures: &[String],
        host: &mut dyn ChatHost,
    ) -> Result<String, String> {
        let content = host.read(path).ok_or_else(|| {
            tr!(
                "brulion::shell::WorkspaceChats",
                "The conversation could not be saved."
            )
        })?;
        let trimmed = question.trim();
        let body = if pictures.is_empty() {
            trimmed.to_owned()
        } else {
            let refs: Vec<&str> = pictures.iter().map(String::as_str).collect();
            with_pictures(trimmed, &refs)
        };
        let now = host.now();
        let lang = host.language().to_owned();
        let side_content = side_chat(&content, path, &body, Some(now.datetime), &lang);
        if side_content.is_empty() {
            return Err(tr!(
                "brulion::shell::WorkspaceChats",
                "There is no question to answer: write one."
            ));
        }
        let title = chat_page_title(trimmed, now.date(), &lang);
        let candidate = format!("{title}.md");
        let dest = unique_path(&candidate, |p| host.exists(p));
        host.create(&dest, &side_content).map_err(|_| {
            tr!(
                "brulion::shell::WorkspaceChats",
                "The conversation could not be saved."
            )
        })?;
        self.lineage.invalidate();
        self.start_turn(&dest, host)?;
        Ok(dest)
    }

    /// Host conversation of a side chat (`""` if not a side chat).
    pub fn side_of(&mut self, path: &str, host: &dyn NotebookHost) -> String {
        self.lineage.side_of(path, host)
    }

    /// Whether `path` is a side chat.
    pub fn is_side_chat(&mut self, path: &str, host: &dyn NotebookHost) -> bool {
        !self.side_of(path, host).is_empty()
    }

    /// Text of the last assistant message in `path` (`""` if none).
    pub fn last_answer(&self, path: &str, host: &dyn NotebookHost) -> String {
        let Some(content) = host.read(path) else {
            return String::new();
        };
        let conv = parse_chat(&content);
        conv.messages
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant)
            .map(|m| m.text.clone())
            .unwrap_or_default()
    }

    // ---- wake-parent & auto-archive -------------------------------------------------------------

    /// Configures whether finishing/failing/asking/stopping `child_path` wakes its parent.
    pub fn set_wake(&mut self, child_path: &str, wake: bool) {
        if wake {
            self.wakes.insert(to_lower(child_path), true);
        } else {
            self.wakes.remove(&to_lower(child_path));
        }
    }

    /// Whether `child_path` is armed to wake its parent.
    pub fn wakes_parent(&self, child_path: &str) -> bool {
        self.wakes
            .get(&to_lower(child_path))
            .copied()
            .unwrap_or(false)
    }

    /// Auto-archive threshold in days (`0` = disabled).
    pub fn auto_archive_days(&self) -> i32 {
        self.auto_archive_days
    }

    /// Sets and persists the auto-archive threshold in days (`0` = disabled).
    pub fn set_auto_archive_days(&mut self, days: i32, host: &mut dyn NotebookHost) {
        let clamped = days.max(0);
        self.auto_archive_days = clamped;
        host.local_set(AUTO_ARCHIVE_KEY, Value::Integer(i64::from(clamped)));
    }

    /// Archives untouched non-pinned, idle conversations older than `auto_archive_days`.
    /// Returns the number of newly archived conversations.
    pub fn archive_untouched(&mut self, host: &mut dyn NotebookHost) -> usize {
        if self.auto_archive_days <= 0 {
            return 0;
        }
        let cutoff_ms = host.now_utc_ms() - i64::from(self.auto_archive_days) * 86_400_000;
        let mut archived = 0usize;
        let files = host.files();
        for path in files {
            if !is_conversation_path(&path) || self.is_running(&path) {
                continue;
            }
            let Some(modified) = host.modified_utc_ms(&path) else {
                continue;
            };
            if modified > cutoff_ms {
                continue;
            }
            let Some(content) = host.read(&path) else {
                continue;
            };
            let conv = parse_chat(&content);
            if conv.pinned || conv.archived {
                continue;
            }
            let updated = set_mark(&content, Mark::Archived, true, host.language());
            if host.write(&path, &updated).is_ok() {
                archived += 1;
                self.events.push(ChatEvent::ConversationChanged { path });
            }
        }
        archived
    }

    // ---- Code-mode threads, checkpoints, work log -----------------------------------------------

    /// Reads the Code-mode [`CodePlace`] of a thread conversation from its frontmatter and host projects.
    pub fn thread_place(&self, path: &str, host: &dyn ChatHost) -> CodePlace {
        let Some(content) = host.read(path) else {
            return CodePlace::default();
        };
        let project_id = frontmatter_field(&content, "project");
        if project_id.is_empty() {
            return CodePlace::default();
        }
        let mut place = self.place_for_project(&project_id, host);
        let wt = frontmatter_field(&content, "worktree");
        if !wt.is_empty() {
            place.worktree = wt.clone();
            place.folder = wt;
        }
        let branch = frontmatter_field(&content, "branch");
        if !branch.is_empty() {
            place.branch = branch;
        }
        let thread = frontmatter_field(&content, "thread");
        if !thread.is_empty() {
            place.thread = thread;
        }
        let pr = frontmatter_field(&content, "pr");
        if !pr.is_empty() {
            place.pull_request = pr;
        }
        place
    }

    /// Working folder of a Code thread (`""` for regular notebook conversations).
    pub fn thread_folder(&self, path: &str, host: &dyn ChatHost) -> String {
        self.thread_place(path, host).folder
    }

    /// Records a worktree and branch in a Code thread's frontmatter.
    pub fn set_thread_worktree(
        &mut self,
        path: &str,
        worktree: &str,
        branch: &str,
        host: &mut dyn NotebookHost,
    ) -> bool {
        let Some(content) = host.read(path) else {
            return false;
        };
        let mut updated = set_field(&content, "worktree", worktree);
        updated = set_field(&updated, "branch", branch);
        if host.write(path, &updated).is_err() {
            return false;
        }
        self.events.push(ChatEvent::ConversationChanged {
            path: path.to_owned(),
        });
        true
    }

    /// Lists all Code threads belonging to `project_id`.
    pub fn threads_in(&self, project_id: &str, host: &dyn NotebookHost) -> Vec<String> {
        let mut out = Vec::new();
        for path in host.files() {
            if !is_conversation_path(&path) {
                continue;
            }
            if let Some(content) = host.read(&path)
                && frontmatter_field(&content, "project") == project_id
            {
                out.push(path);
            }
        }
        out.sort();
        out
    }

    /// Finds `#thread` mentions in `text` and resolves them against threads in `project_id`.
    pub fn hash_mentions(
        &self,
        project_id: &str,
        text: &str,
        host: &dyn NotebookHost,
    ) -> Vec<HashMention> {
        let named = threads_named(text);
        if named.is_empty() {
            return Vec::new();
        }
        let threads = self.threads_in(project_id, host);
        let mut out = Vec::new();
        for query in named {
            let q = to_lower(&query);
            for path in &threads {
                let name = self.name_of(path);
                if to_lower(&name).contains(&q)
                    && !out.iter().any(|h: &HashMention| h.path == *path)
                {
                    out.push(HashMention {
                        path: path.clone(),
                        name,
                    });
                }
            }
        }
        out
    }

    /// Stored git checkpoints for `path`.
    pub fn checkpoints(&self, path: &str, host: &dyn NotebookHost) -> Vec<CheckpointRow> {
        let Some(all) = host.local_get(CHECKPOINTS_KEY) else {
            return Vec::new();
        };
        let list = all.to_object().value(&to_lower(path)).to_array();
        list.into_iter()
            .filter_map(|v| {
                let o = v.to_object();
                let id = o.value("id").to_qstring();
                if !is_valid_checkpoint_id(&id) {
                    return None;
                }
                Some(CheckpointRow {
                    message: o.value("message").to_int().max(0) as usize,
                    id,
                    turn_id: o.value("turn").to_qstring(),
                    at: o.value("at").to_qstring(),
                })
            })
            .collect()
    }

    /// Most recent checkpoint of `path`, if any.
    pub fn last_checkpoint(&self, path: &str, host: &dyn NotebookHost) -> Option<CheckpointRow> {
        self.checkpoints(path, host).pop()
    }

    /// Checkpoint recorded for 1-based user message `message_number`.
    pub fn checkpoint_of(
        &self,
        path: &str,
        message_number: usize,
        host: &dyn NotebookHost,
    ) -> Option<CheckpointRow> {
        self.checkpoints(path, host)
            .into_iter()
            .rfind(|c| c.message == message_number)
    }

    /// Restores the git checkpoint `checkpoint_id` in `path`'s Code folder.
    pub fn restore_checkpoint(
        &mut self,
        path: &str,
        checkpoint_id: &str,
        host: &mut dyn ChatHost,
    ) -> Result<(), String> {
        if !is_valid_checkpoint_id(checkpoint_id) {
            return Err("Invalid checkpoint id".to_owned());
        }
        let place = self.thread_place(path, host);
        if place.folder.is_empty() {
            return Err("Conversation has no Code folder".to_owned());
        }
        host.restore_checkpoint(&place.folder, checkpoint_id)
            .map_err(|e| {
                tr!(
                    "brulion::shell::WorkspaceChats",
                    "The files could not be put back: %1",
                    e
                )
            })
    }

    /// Stored work-log entries for `path` (from device-local store).
    pub fn work_log(&self, path: &str, host: &dyn NotebookHost) -> Vec<Object> {
        let Some(all) = host.local_get(WORK_LOG_KEY) else {
            return Vec::new();
        };
        all.to_object()
            .value(&to_lower(path))
            .items()
            .iter()
            .map(Value::to_object)
            .collect()
    }

    // ---- title regeneration ---------------------------------------------------------------------

    pub fn can_regenerate_titles(&self, host: &dyn ChatHost) -> bool {
        TitleRegenerator::can_regenerate(host)
    }

    pub fn regenerating_title(&self, path: &str) -> bool {
        self.titles.regenerating(path)
    }

    /// Starts an AI title regeneration for `path`.
    pub fn regenerate_title(&mut self, path: &str, host: &mut dyn ChatHost) -> bool {
        let name = self.name_of(path);
        let place = self.thread_place(path, host);
        let mut titles = std::mem::take(&mut self.titles);
        let started = titles
            .regenerate(path, &name, &place.project_name, host)
            .is_some();
        self.titles = titles;
        for ev in self.titles.take_events() {
            self.events.push(ChatEvent::Title(ev));
        }
        started
    }

    // ---- live snapshot (`RemoteChats`) ----------------------------------------------------------

    /// Current live revision (incremented on every visible chat/turn state change).
    pub fn live_revision(&self) -> i64 {
        self.live_revision
    }

    /// Builds a [`RemoteChats`] snapshot of active and recently ended conversations (plus an
    /// optional full [`RemoteChatDetail`] for `detail_path`).
    pub fn own_chats(&self, detail_path: &str, host: &dyn ChatHost) -> RemoteChats {
        let mut out = RemoteChats {
            revision: self.live_revision,
            ..RemoteChats::default()
        };

        // Partners available on this device.
        for p in self.partners(host).into_iter().take(MAX_REMOTE_PARTNERS) {
            let running =
                self.active
                    .values()
                    .filter(|b| match b {
                        ActiveBackend::BuiltinAi { .. } => p.id.is_empty(),
                        ActiveBackend::Agent { partner }
                        | ActiveBackend::Extension { partner, .. } => *partner == p.id,
                    })
                    .count() as i32;
            out.agents.push(RemoteChatPartner {
                id: p.id,
                name: p.name,
                running,
            });
        }

        // Collect active + recently ended paths (unique, active first).
        let mut seen = HashSet::new();
        let mut ordered: Vec<(String, String)> = Vec::new();
        for p in self.active.keys() {
            if seen.insert(to_lower(p)) {
                ordered.push((p.clone(), String::new()));
            }
        }
        for (p, t) in &self.turns {
            if (!t.failure.is_empty() || t.queued) && seen.insert(to_lower(p)) {
                ordered.push((p.clone(), String::new()));
            }
        }
        for e in self.ended.iter().rev() {
            if seen.insert(to_lower(&e.path)) {
                ordered.push((e.path.clone(), e.ended_iso.clone()));
            }
        }

        for (path, ended_iso) in ordered.into_iter().take(MAX_REMOTE_CHATS) {
            let content = host.read(&path).unwrap_or_default();
            let conv = parse_chat(&content);
            let partner = conv.partner.clone();
            let place = self.thread_place(&path, host);
            let turn = self.turns.get(&path);
            let q_title = self
                .question(&path)
                .map(|q| q.title.clone())
                .unwrap_or_default();
            out.chats.push(RemoteChat {
                path: path.clone(),
                name: self.name_of(&path),
                partner_name: self.partner_label(&partner, host),
                partner,
                state: self.state_of(&path).to_owned(),
                status: turn.map(|t| t.status.clone()).unwrap_or_default(),
                question: q_title,
                failure: turn.map(|t| t.failure.clone()).unwrap_or_default(),
                project: place.project,
                worktree: place.worktree,
                branch: place.branch,
                messages: conv.messages.len() as i32,
                waiting: self.queued(&path).len() as i32,
                held: self.queue_held(&path),
                ended: ended_iso,
                changed: self.changed_files(&path).len() as i32,
            });
        }

        if !detail_path.is_empty() && host.exists(detail_path) {
            out.detail = Some(self.build_detail(detail_path, host));
        }
        out
    }

    fn build_detail(&self, path: &str, host: &dyn ChatHost) -> RemoteChatDetail {
        let turn = self.turns.get(path);
        let (partial, partial_cut) = turn
            .map(|t| keep_end(&t.partial, MAX_LIVE_TEXT_CHARS))
            .unwrap_or_default();
        let thoughts = turn
            .map(|t| keep_end(&t.all_thoughts, MAX_LIVE_THOUGHTS_CHARS).0)
            .unwrap_or_default();
        let tools: Vec<RemoteChatTool> = turn
            .map(|t| {
                t.tools
                    .iter()
                    .take(MAX_LIVE_TOOLS)
                    .map(|c| RemoteChatTool {
                        title: if c.title.is_empty() {
                            c.kind.clone()
                        } else {
                            c.title.clone()
                        },
                        status: c.status.clone(),
                        kind: c.kind.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let plan: Vec<RemoteChatStep> = turn
            .map(|t| {
                t.plan
                    .iter()
                    .take(MAX_LIVE_STEPS)
                    .map(|s| RemoteChatStep {
                        content: s.content.clone(),
                        status: s.status.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let question = match self.question(path) {
            Some(q) => {
                let first_diff = q.diffs.first();
                RemoteChatQuestion {
                    text: left(&q.title, MAX_QUESTION_CHARS).to_owned(),
                    details: left(&q.details, MAX_QUESTION_CHARS).to_owned(),
                    options: q
                        .options
                        .iter()
                        .take(MAX_QUESTION_OPTIONS)
                        .cloned()
                        .collect(),
                    plan: left(&q.plan, MAX_QUESTION_CHARS).to_owned(),
                    file: first_diff.map(|d| d.path.clone()).unwrap_or_default(),
                    old_text: first_diff
                        .map(|d| left(&d.old_text, MAX_QUESTION_CHARS).to_owned())
                        .unwrap_or_default(),
                    new_text: first_diff
                        .map(|d| left(&d.new_text, MAX_QUESTION_CHARS).to_owned())
                        .unwrap_or_default(),
                }
            }
            None => RemoteChatQuestion::default(),
        };
        let waiting: Vec<String> = self
            .queued(path)
            .iter()
            .take(MAX_LIVE_WAITING)
            .map(|w| w.text.clone())
            .collect();
        let options: Vec<RemoteChatOption> = self
            .agent_options(path, host)
            .into_iter()
            .take(MAX_LIVE_OPTIONS)
            .map(|o| RemoteChatOption {
                id: o.id,
                name: o.name,
                description: o.description,
                boolean: o.boolean,
                current: o.current,
                current_name: o.current_name,
                choices: o
                    .choices
                    .into_iter()
                    .take(MAX_OPTION_CHOICES)
                    .map(|c| RemoteChatChoice {
                        value: c.value,
                        name: c.name,
                        group: c.group,
                    })
                    .collect(),
            })
            .collect();

        let messages = host
            .read(path)
            .map(|c| parse_chat(&c).messages.len() as i32)
            .unwrap_or(0);

        RemoteChatDetail {
            path: path.to_owned(),
            state: self.state_of(path).to_owned(),
            status: turn.map(|t| t.status.clone()).unwrap_or_default(),
            partial,
            partial_cut,
            thoughts,
            failure: turn.map(|t| t.failure.clone()).unwrap_or_default(),
            tools,
            plan,
            question,
            waiting,
            held: self.queue_held(path),
            options,
            messages,
        }
    }

    // ---- vault lifecycle hooks ------------------------------------------------------------------

    pub fn on_path_renamed(&mut self, from: &str, to: &str, host: &mut dyn NotebookHost) {
        self.lineage.invalidate();
        self.agents.on_renamed(from, to, host);
        if let Some(mut turn) = self.turns.remove(from) {
            turn.path = to.to_owned();
            self.turns.insert(to.to_owned(), turn);
        }
        if let Some(b) = self.active.remove(from) {
            match &b {
                ActiveBackend::BuiltinAi { handle } => {
                    self.ai_handles.insert(*handle, to.to_owned());
                }
                ActiveBackend::Extension { handle, .. } => {
                    self.ext_handles.insert(*handle, to.to_owned());
                }
                ActiveBackend::Agent { .. } => {}
            }
            self.active.insert(to.to_owned(), b);
        }
        if let Some(q) = self.queues.remove(from) {
            self.queues.insert(to.to_owned(), q);
        }
        if self.held_queues.remove(from) {
            self.held_queues.insert(to.to_owned());
        }
        if self.held_for_wake.remove(from) {
            self.held_for_wake.insert(to.to_owned());
        }
        if self.wakes.remove(&to_lower(from)).is_some() {
            self.wakes.insert(to_lower(to), true);
        }
        if self.unread.remove(&to_lower(from)) {
            self.unread.insert(to_lower(to));
            self.save_unread(host);
        }
        if let Some(d) = self.drafts.remove(&to_lower(from)) {
            self.drafts.insert(to_lower(to), d);
        }
        self.bump_live();
        self.events.push(ChatEvent::ConversationRenamed {
            from: from.to_owned(),
            to: to.to_owned(),
        });
    }

    pub fn on_path_removed(&mut self, path: &str, host: &mut dyn NotebookHost) {
        self.lineage.invalidate();
        self.turns.remove(path);
        self.queues.remove(path);
        self.held_queues.remove(path);
        self.held_for_wake.remove(path);
        self.wakes.remove(&to_lower(path));
        if self.unread.remove(&to_lower(path)) {
            self.save_unread(host);
            self.events.push(ChatEvent::UnreadChanged);
        }
        self.drafts.remove(&to_lower(path));
        self.ended.retain(|e| !eq_ignoring_case(&e.path, path));
        self.bump_live();
        self.events.push(ChatEvent::ConversationRemoved {
            path: path.to_owned(),
        });
    }

    pub fn on_files_changed(&mut self, paths: &[String]) {
        self.lineage.on_files_changed(paths);
    }

    /// Resets all notebook-bound state (e.g. when switching or closing a notebook).
    pub fn reset(&mut self, host: &mut dyn ChatHost) {
        self.stop_all(host);
        self.titles.stop_all(host);
        self.agents.reset(host);
        self.lineage.invalidate();
        self.schedules.unload();
        self.turns.clear();
        self.active.clear();
        self.ai_handles.clear();
        self.ext_handles.clear();
        self.ext_questions.clear();
        self.queues.clear();
        self.held_queues.clear();
        self.held_for_wake.clear();
        self.shown.clear();
        self.wakes.clear();
        self.wake_times.clear();
        self.unread.clear();
        self.drafts.clear();
        self.rewind_snapshot = None;
        self.ended.clear();
        self.bump_live();
    }

    // ---- internal turn execution ----------------------------------------------------------------

    fn effective_default_partner(&self, host: &dyn ChatHost) -> String {
        if !self.default_partner.is_empty() {
            let available = self
                .partners(host)
                .iter()
                .any(|p| p.id == self.default_partner);
            if available {
                return self.default_partner.clone();
            }
        }
        if host.ai_usable() {
            return String::new();
        }
        self.partners(host)
            .into_iter()
            .next()
            .map(|p| p.id)
            .unwrap_or_default()
    }

    fn place_for_project(&self, project_id: &str, host: &dyn ChatHost) -> CodePlace {
        if project_id.is_empty() {
            return CodePlace::default();
        }
        if project_id == SCRATCH_PROJECT {
            return CodePlace {
                project: SCRATCH_PROJECT.to_owned(),
                project_name: "Scratch".to_owned(),
                ..CodePlace::default()
            };
        }
        match host.project(project_id) {
            Some(p) => CodePlace {
                project: p.id,
                project_name: p.name,
                folder: p.folder,
                remote: p.remote,
                host_name: p.host_id,
                ..CodePlace::default()
            },
            None => CodePlace {
                project: project_id.to_owned(),
                ..CodePlace::default()
            },
        }
    }

    fn start_turn(&mut self, path: &str, host: &mut dyn ChatHost) -> Result<(), String> {
        let content = host.read(path).ok_or_else(|| {
            tr!(
                "brulion::shell::WorkspaceChats",
                "The conversation could not be saved."
            )
        })?;
        let conv = parse_chat(&content);
        let partner = conv.partner.clone();
        let budget = if host.ai_is_local() && partner.is_empty() {
            DEVICE_BUDGET
        } else {
            NETWORK_BUDGET
        };
        let from = first_sent(&conv, budget);
        let hist = chat_history(&conv, from, true);
        if hist.is_empty() {
            return Err(tr!(
                "brulion::shell::WorkspaceChats",
                "There is no question to answer: write one."
            ));
        }

        // Take a git checkpoint before a local Code-mode turn.
        let place = self.thread_place(path, host);
        if !place.is_empty()
            && !place.remote
            && !place.folder.is_empty()
            && host.is_git_repo(&place.folder)
        {
            let msg_num = conv.messages.len();
            if let Ok(cp_id) =
                host.take_checkpoint(&place.folder, &format!("brulion turn {msg_num}"))
                && is_valid_checkpoint_id(&cp_id)
            {
                self.record_checkpoint(
                    path,
                    CheckpointRow {
                        message: msg_num,
                        id: cp_id,
                        turn_id: String::new(),
                        at: format_iso_utc(host.now_utc_ms()),
                    },
                    host,
                );
            }
        }

        // Grant chat tools to agents below MAX_DEPTH.
        let depth = self.lineage.depth(path, host);
        let is_child = depth > 0;
        self.agents.grant_conversation(path, depth < MAX_DEPTH);

        let now_mono = host.monotonic_ms();
        let turn = self
            .turns
            .entry(path.to_owned())
            .or_insert_with(|| ChatTurn {
                path: path.to_owned(),
                ..ChatTurn::default()
            });
        turn.running = true;
        turn.queued = false;
        turn.failure.clear();
        turn.tools.clear();
        turn.plan.clear();
        turn.started_at_ms = Some(now_mono);
        turn.clear_partial();

        if is_agent(&partner) {
            let res = self
                .agents
                .run(path, &partner, &hist, &conv.page, &place, is_child, host);
            if let Err(err) = res {
                if let Some(t) = self.turns.get_mut(path) {
                    t.running = false;
                    t.failure = err.clone();
                }
                self.bump_live();
                self.events.push(ChatEvent::TurnChanged {
                    path: path.to_owned(),
                });
                return Err(err);
            }
            self.active.insert(
                path.to_owned(),
                ActiveBackend::Agent {
                    partner: partner.clone(),
                },
            );
            self.reconcile_agent_events(host);
        } else if !partner.is_empty() {
            let last_msg = hist.last().expect("hist checked non-empty");
            match host.extension_run(&partner, path, &last_msg.content, &hist, &last_msg.images) {
                Ok(handle) => {
                    self.ext_handles.insert(handle, path.to_owned());
                    self.active.insert(
                        path.to_owned(),
                        ActiveBackend::Extension { handle, partner },
                    );
                }
                Err(err) => {
                    if let Some(t) = self.turns.get_mut(path) {
                        t.running = false;
                        t.failure = err.clone();
                    }
                    self.bump_live();
                    self.events.push(ChatEvent::TurnChanged {
                        path: path.to_owned(),
                    });
                    return Err(err);
                }
            }
        } else {
            if !host.ai_usable() {
                let err = tr!(
                    "brulion::shell::WorkspaceChats",
                    "The AI assistant is off: switch it on in Settings → AI."
                );
                if let Some(t) = self.turns.get_mut(path) {
                    t.running = false;
                    t.failure = err.clone();
                }
                self.bump_live();
                return Err(err);
            }
            let mut req = AiRequest::default();
            for m in &hist {
                let mut imgs = Vec::new();
                for pic in &m.images {
                    if let Some(bytes) = host.read_binary(pic) {
                        imgs.push(AiImage {
                            data: bytes,
                            media_type: mime_for_picture(pic).to_owned(),
                        });
                    }
                }
                req.messages.push(AiMessage {
                    role: m.role.to_owned(),
                    content: m.content.clone(),
                    images: imgs,
                    ..AiMessage::default()
                });
            }
            match host.ai_send(req) {
                Ok(handle) => {
                    self.ai_handles.insert(handle, path.to_owned());
                    self.active
                        .insert(path.to_owned(), ActiveBackend::BuiltinAi { handle });
                }
                Err(err) => {
                    if let Some(t) = self.turns.get_mut(path) {
                        t.running = false;
                        t.failure = err.clone();
                    }
                    self.bump_live();
                    self.events.push(ChatEvent::TurnChanged {
                        path: path.to_owned(),
                    });
                    return Err(err);
                }
            }
        }

        self.bump_live();
        self.events.push(ChatEvent::TurnChanged {
            path: path.to_owned(),
        });
        self.events.push(ChatEvent::RunningChanged);
        Ok(())
    }

    fn finish_turn(&mut self, path: &str, answer_text: &str, host: &mut dyn ChatHost) {
        let mut final_text = answer_text.trim().to_owned();
        let (tools, plan, started_at) = self
            .turns
            .get(path)
            .map(|t| (t.tools.clone(), t.plan.clone(), t.started_at_ms))
            .unwrap_or_default();

        if final_text.is_empty() && !tools.is_empty() {
            let (steps, titles) = ended_tools(&tools);
            final_text = tools_answer(&steps, &titles);
        }

        let mut message_number = 0usize;
        if !final_text.is_empty()
            && let Some(content) = host.read(path)
        {
            let now = host.now();
            let lang = host.language().to_owned();
            let updated = append_message(
                &content,
                Role::Assistant,
                &final_text,
                Some(now.datetime),
                &lang,
            );
            if host.write(path, &updated).is_ok() {
                message_number = parse_chat(&updated).messages.len();
            } else {
                self.fail_turn(
                    path,
                    &tr!(
                        "brulion::shell::WorkspaceChats",
                        "The answer could not be saved."
                    ),
                    host,
                );
                return;
            }
        }

        if message_number > 0 && (!tools.is_empty() || !plan.is_empty()) {
            let seconds = started_at
                .map(|s| host.monotonic_ms().saturating_sub(s) / 1000)
                .unwrap_or(0) as i64;
            self.keep_work_log(path, message_number, seconds, &tools, &plan, host);
        }

        if let Some(turn) = self.turns.get_mut(path) {
            turn.running = false;
            turn.queued = false;
            turn.status.clear();
            turn.clear_partial();
        }
        self.record_ended(path, host);

        if !self.is_shown(path) {
            self.mark_unread(path, true, host);
        }
        self.notify_if_needed(path, "answered", &final_text, host);
        self.bump_live();
        self.events.push(ChatEvent::ConversationChanged {
            path: path.to_owned(),
        });
        self.events.push(ChatEvent::TurnChanged {
            path: path.to_owned(),
        });
        self.events.push(ChatEvent::RunningChanged);

        // Dispatch next queued message if not held.
        if !self.held_queues.contains(path) {
            self.dispatch_next_queued(path, host);
        }

        // Wake parent if this was a waking sub-conversation.
        self.maybe_wake_parent(path, Wake::Answered, &final_text, host);
    }

    fn fail_turn(&mut self, path: &str, error: &str, host: &mut dyn ChatHost) {
        if let Some(turn) = self.turns.get_mut(path) {
            turn.running = false;
            turn.queued = false;
            turn.status.clear();
            turn.failure = error.to_owned();
            turn.clear_partial();
        }
        if self.queues.get(path).is_some_and(|q| !q.is_empty()) {
            self.held_queues.insert(path.to_owned());
            self.events.push(ChatEvent::QueueChanged {
                path: path.to_owned(),
            });
        }
        self.record_ended(path, host);
        self.notify_if_needed(path, "failed", error, host);
        self.bump_live();
        self.events.push(ChatEvent::TurnChanged {
            path: path.to_owned(),
        });
        self.events.push(ChatEvent::RunningChanged);

        self.maybe_wake_parent(path, Wake::Failed, error, host);
    }

    fn reconcile_agent_events(&mut self, host: &mut dyn ChatHost) {
        let events = self.agents.take_events();
        for ev in events {
            match &ev {
                AgentEvent::Progress {
                    path,
                    text,
                    thoughts,
                } => {
                    let changed = self
                        .turns
                        .get_mut(path)
                        .is_some_and(|turn| turn.set_partial(text, thoughts, ""));
                    if changed {
                        self.bump_live();
                        self.events
                            .push(ChatEvent::TurnChanged { path: path.clone() });
                    }
                }
                AgentEvent::Status { path, text } => {
                    let changed = if let Some(turn) = self.turns.get_mut(path)
                        && turn.status != *text
                    {
                        turn.status = text.clone();
                        true
                    } else {
                        false
                    };
                    if changed {
                        self.bump_live();
                        self.events
                            .push(ChatEvent::TurnChanged { path: path.clone() });
                    }
                }
                AgentEvent::ActivityChanged { path } => {
                    let tools = self.agents.tools(path);
                    let plan = self.agents.plan(path);
                    let updated = if let Some(turn) = self.turns.get_mut(path) {
                        turn.tools = tools;
                        turn.plan = plan;
                        true
                    } else {
                        false
                    };
                    if updated {
                        self.bump_live();
                        self.events
                            .push(ChatEvent::TurnChanged { path: path.clone() });
                    }
                }
                AgentEvent::QuestionChanged { path } => {
                    self.bump_live();
                    self.events
                        .push(ChatEvent::QuestionChanged { path: path.clone() });
                    if let Some(q) = self.agents.question(path).cloned() {
                        self.notify_if_needed(path, "asking", &q.title, host);
                        self.maybe_wake_parent(path, Wake::Asking, &q.title, host);
                    }
                }
                AgentEvent::Finished { path, text, .. } => {
                    let p = path.clone();
                    let t = text.clone();
                    let tools = self.agents.tools(&p);
                    let plan = self.agents.plan(&p);
                    if (!tools.is_empty() || !plan.is_empty())
                        && let Some(turn) = self.turns.get_mut(&p)
                    {
                        turn.tools = tools;
                        turn.plan = plan;
                    }
                    self.active.remove(&p);
                    self.finish_turn(&p, &t, host);
                }
                AgentEvent::Failed { path, error } => {
                    let p = path.clone();
                    let e = error.clone();
                    self.active.remove(&p);
                    self.fail_turn(&p, &e, host);
                }
                AgentEvent::OwnTurnStarted { path } => {
                    let partner = self.partner_of(path, host);
                    self.active
                        .insert(path.clone(), ActiveBackend::Agent { partner });
                    let turn = self.turns.entry(path.clone()).or_insert_with(|| ChatTurn {
                        path: path.clone(),
                        ..ChatTurn::default()
                    });
                    turn.running = true;
                    turn.started_at_ms = Some(host.monotonic_ms());
                    self.bump_live();
                    self.events
                        .push(ChatEvent::TurnChanged { path: path.clone() });
                    self.events.push(ChatEvent::RunningChanged);
                }
                AgentEvent::CheckpointRecorded {
                    path,
                    turn_id,
                    checkpoint_id,
                    at,
                } => {
                    let msg_num = host
                        .read(path)
                        .map(|c| parse_chat(&c).messages.len())
                        .unwrap_or(0);
                    if is_valid_checkpoint_id(checkpoint_id) {
                        self.record_checkpoint(
                            path,
                            CheckpointRow {
                                message: msg_num,
                                id: checkpoint_id.clone(),
                                turn_id: turn_id.clone(),
                                at: at.clone(),
                            },
                            host,
                        );
                    }
                }
                AgentEvent::PartnersChanged => {
                    self.events.push(ChatEvent::PartnersChanged);
                }
                _ => {}
            }
            self.events.push(ChatEvent::Agent(ev));
        }
    }

    fn enqueue(&mut self, path: &str, text: &str, pictures: &[String], is_wake: bool) {
        self.queues
            .entry(path.to_owned())
            .or_default()
            .push(WaitingMessage {
                text: text.to_owned(),
                pictures: pictures.to_vec(),
                is_wake,
            });
        self.bump_live();
        self.events.push(ChatEvent::QueueChanged {
            path: path.to_owned(),
        });
    }

    fn dispatch_next_queued(&mut self, path: &str, host: &mut dyn ChatHost) {
        let next = self.queues.get_mut(path).and_then(|q| {
            if q.is_empty() {
                None
            } else {
                Some(q.remove(0))
            }
        });
        let Some(msg) = next else {
            return;
        };
        if self.queues.get(path).is_some_and(Vec::is_empty) {
            self.queues.remove(path);
        }
        self.bump_live();
        self.events.push(ChatEvent::QueueChanged {
            path: path.to_owned(),
        });
        let _ = self.send(path, &msg.text, "", &msg.pictures, "", "", host);
    }

    fn maybe_wake_parent(
        &mut self,
        child_path: &str,
        wake: Wake,
        text: &str,
        host: &mut dyn ChatHost,
    ) {
        if !self.wakes.remove(&to_lower(child_path)).unwrap_or(false) {
            return;
        }
        let parent = self.lineage.parent_of(child_path, host);
        if parent.is_empty() || !host.exists(&parent) {
            return;
        }
        let parent_key = to_lower(&parent);
        let now_mono = host.monotonic_ms();
        let hour_ms = 3_600_000u64;
        let stamps = self.wake_times.entry(parent_key.clone()).or_default();
        stamps.retain(|&t| now_mono.saturating_sub(t) < hour_ms);

        let is_archived = host.read(&parent).is_some_and(|c| parse_chat(&c).archived);

        let held = if is_archived {
            WakeHeld::Archived
        } else if stamps.len() >= MAX_WAKES_PER_HOUR {
            WakeHeld::Limit
        } else {
            WakeHeld::No
        };

        let msg = wake_message(
            wake,
            child_path,
            text,
            host.language(),
            held,
            MAX_WAKES_PER_HOUR as i32,
        );

        if held != WakeHeld::No {
            self.enqueue(&parent, &msg, &[], true);
            self.held_queues.insert(parent.clone());
            self.held_for_wake.insert(parent.clone());
            self.events.push(ChatEvent::QueueChanged { path: parent });
            return;
        }

        stamps.push(now_mono);
        if self.is_running(&parent) {
            self.enqueue(&parent, &msg, &[], true);
        } else {
            let _ = self.send(&parent, &msg, "", &[], "", "", host);
        }
    }

    fn keep_work_log(
        &mut self,
        path: &str,
        number: usize,
        seconds: i64,
        tools: &[ToolCall],
        plan: &[PlanEntry],
        host: &mut dyn NotebookHost,
    ) {
        let mut all = host
            .local_get(WORK_LOG_KEY)
            .map(|v| v.to_object())
            .unwrap_or_default();
        let key = to_lower(path);
        let mut list = all.value(&key).to_array();
        let mut entry = work_log_entry(number, seconds, tools, plan);
        entry.insert("at", host.now_utc_ms());
        list.push(Value::Object(entry));
        if list.len() > MAX_WORK_LOG_ENTRIES {
            let drain = list.len() - MAX_WORK_LOG_ENTRIES;
            list.drain(..drain);
        }
        all.insert(key.as_str(), Value::Array(list));
        host.local_set(WORK_LOG_KEY, Value::Object(all));
        self.events.push(ChatEvent::WorkLogChanged {
            path: path.to_owned(),
        });
    }

    fn record_checkpoint(&mut self, path: &str, row: CheckpointRow, host: &mut dyn NotebookHost) {
        let mut all = host
            .local_get(CHECKPOINTS_KEY)
            .map(|v| v.to_object())
            .unwrap_or_default();
        let key = to_lower(path);
        let mut list = all.value(&key).to_array();
        let mut item = Object::new();
        item.insert("message", row.message as i64);
        item.insert("id", row.id.as_str());
        if !row.turn_id.is_empty() {
            item.insert("turn", row.turn_id.as_str());
        }
        if !row.at.is_empty() {
            item.insert("at", row.at.as_str());
        }
        list.push(Value::Object(item));
        if list.len() > MAX_CHECKPOINTS {
            let drain = list.len() - MAX_CHECKPOINTS;
            list.drain(..drain);
        }
        all.insert(key.as_str(), Value::Array(list));
        host.local_set(CHECKPOINTS_KEY, Value::Object(all));
        self.events.push(ChatEvent::CheckpointsChanged {
            path: path.to_owned(),
        });
    }

    fn save_unread(&self, host: &mut dyn NotebookHost) {
        let list: Vec<Value> = self
            .unread
            .iter()
            .map(|p| Value::from(p.as_str()))
            .collect();
        host.local_set(UNREAD_KEY, Value::Array(list));
    }

    fn notify_if_needed(&self, path: &str, kind: &str, body: &str, host: &mut dyn ChatHost) {
        let should = match self.notify_mode {
            NotifyMode::Off => false,
            NotifyMode::Background => !self.is_shown(path),
            NotifyMode::Always => true,
        };
        if !should {
            return;
        }
        host.notify(ChatNotification {
            path: path.to_owned(),
            title: self.name_of(path),
            body: left(&simplified(body), 200).to_owned(),
            kind: kind.to_owned(),
        });
    }

    fn record_ended(&mut self, path: &str, host: &dyn NotebookHost) {
        let now_utc = host.now_utc_ms();
        self.ended.retain(|e| !eq_ignoring_case(&e.path, path));
        self.ended.push(EndedChat {
            path: path.to_owned(),
            ended_at_utc_ms: now_utc,
            ended_iso: format_iso_utc(now_utc),
        });
        self.prune_ended(now_utc);
    }

    fn prune_ended(&mut self, now_utc_ms: i64) {
        let window_ms = i64::from(RECENT_CHAT_MINUTES) * 60 * 1000;
        self.ended
            .retain(|e| now_utc_ms.saturating_sub(e.ended_at_utc_ms) <= window_ms);
    }

    fn bump_live(&mut self) {
        self.live_revision += 1;
    }

    /// Maximum running sub-conversations allowed under one parent (convenience wrapper).
    pub fn can_spawn_child(&mut self, parent: &str, host: &dyn NotebookHost) -> Result<(), String> {
        let depth = self.lineage.depth(parent, host);
        if depth >= MAX_DEPTH {
            return Err(format!(
                "Too deep: at most {MAX_DEPTH} levels of sub-conversations"
            ));
        }
        let active_keys: HashSet<String> = self.active.keys().map(|k| to_lower(k)).collect();
        let running = self
            .lineage
            .running_children(parent, host, |child| active_keys.contains(&to_lower(child)));
        if running >= MAX_RUNNING_CHILDREN {
            return Err(format!(
                "At most {MAX_RUNNING_CHILDREN} sub-conversations running at once"
            ));
        }
        Ok(())
    }
}

struct ChatsScheduleRunner<'a> {
    chats: &'a mut WorkspaceChats,
    host: &'a mut dyn ChatHost,
}

impl ScheduleRunner for ChatsScheduleRunner<'_> {
    fn ready(&self) -> bool {
        true
    }

    fn partner_available(&self, partner: &str) -> bool {
        self.chats
            .partners(self.host)
            .iter()
            .any(|p| p.id == partner)
    }

    fn conversation_exists(&self, path: &str) -> bool {
        self.host.exists(path)
    }

    fn is_running(&self, path: &str) -> bool {
        self.chats.is_running(path)
    }

    fn launch(
        &mut self,
        existing_path: Option<&str>,
        message: &str,
        partner: &str,
        parent: &str,
    ) -> LaunchResult {
        let res = match existing_path {
            Some(path) => self.chats.send(path, message, "", &[], "", "", self.host),
            None => self
                .chats
                .send("", message, "", &[], partner, parent, self.host),
        };
        match res {
            Ok(path) => {
                let name = self.chats.name_of(&path);
                LaunchResult::Started { path, name }
            }
            Err(why) => LaunchResult::Failed(why),
        }
    }
}

fn mime_for_picture(path: &str) -> &'static str {
    match extension(path).as_str() {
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
