//! UI-free AI chat & agent shell controllers — the Rust side of `src/app/shell` (docs/RUST.md
//! Phase 7 "AI chat & agent shell controllers").
//!
//! Designed for Tauri v2, WASM, and CLI hosts with zero Qt dependency, no direct disk/network/
//! process I/O, and no ambient system clock (R7). All side effects pass through the narrow traits
//! in [`host`]; Qt signals become typed event streams (`take_events()`); timers are explicit
//! (`tick()` / `next_timer_ms()`).
//!
//! | Module | C++ (`src/app/shell/`) | Responsibility |
//! |---|---|---|
//! | [`host`] | — | Narrow host traits ([`host::NotebookHost`], [`host::AiCompletionHost`], [`host::ExtensionHost`], [`host::CodeProjectHost`], [`host::AgentHost`], [`host::NotificationHost`], [`host::ChatHost`]) |
//! | [`tools`] | `chattools.{h,cpp}` | [`tools::ToolStep`], [`tools::tool_summary`], [`tools::tools_answer`], [`tools::ended_tools`], [`tools::done_count`] |
//! | [`lineage`] | `chatlineage.{h,cpp}` | [`lineage::ChatLineage`], [`lineage::written_links`], [`lineage::written_parent`], [`lineage::MAX_DEPTH`], [`lineage::MAX_RUNNING_CHILDREN`] |
//! | [`secrets`] | `chatsecrets.{h,cpp}` | [`secrets::ChatSecrets`], [`secrets::SecretRequest`], [`secrets::SecretCard`], [`secrets::SecretReply`], [`secrets::SecretEvent`] |
//! | [`schedules`] | `chatschedules.{h,cpp}` | [`schedules::ChatSchedules`], [`schedules::ScheduleFields`], [`schedules::ScheduleRow`], [`schedules::HookRequest`], [`schedules::HookOutcome`] |
//! | [`titles`] | `chattitles.cpp` | [`titles::TitleRegenerator`], [`titles::TitleOutcome`], [`titles::TitleEvent`] |
//! | [`agents`] | `workspaceagents.{h,cpp}` | [`agents::WorkspaceAgents`], [`agents::AgentConfig`], [`agents::AgentOptionRow`], [`agents::CodePlace`], [`agents::FileChange`], [`agents::UndoReport`], pure helpers (`presets`, `command_line`, `context`, `code_context`, `transcript`, `lines`, `keep_last`, `usage_text`, `plain_output`, `auto_answer`, `text_before`, `agent_option_row`, `remote_end_text`, `remote_error_text`, `device_kind`, `publishes`, `code_file`, `notebook_path`, `host_refusal`) |
//! | [`chats`] | `workspacechats.{h,cpp}` | [`chats::WorkspaceChats`], [`chats::ChatTurn`], [`chats::WaitingMessage`], [`chats::Draft`], [`chats::CheckpointRow`], pure helpers (`split_written`, `tokens_per_second`, `thoughts_tail`, `mention_at`, `with_mention`, `mention_end`, `is_aside`, `aside_question`, `work_log_entry`) |
//! | [`control`] | `chatcontrol.{h,cpp}` | [`control::ChatControl`] (all 18 remote-control / MCP chat methods, `Caller` scoping, async `chatWait`/`chatLive`/`chatRequestSecret`, `chatNotify` rate limit) |
//! | [`testing`] | `tests/app/shell/fakeacpagent.cpp` | Deterministic in-memory test doubles ([`testing::FakeChatHost`], [`testing::FakeAcpAgent`], [`testing::FakeSecretFs`]) |
//!
//! # Known differences from the C++
//!
//! * Qt signals are replaced by typed event queues drained via `take_events()`.
//! * `QTimer`s are replaced by explicit `tick()` / `next_timer_ms()` calls driven by the host.
//! * `QVariantMap` / `QVariantList` rows are typed structs with `Debug` implemented on every
//!   public type.
//! * Text positions (`mention_at`, `with_mention`, `mention_end`) are UTF-8 byte offsets (R5);
//!   truncation limits (`MAX_*_CHARS`, `thoughts_tail`, `work_log_entry`) count UTF-16 code units
//!   matching the C++ side.
//! * Pluralized `"ChatTools"` strings support both untranslated English `(s)` templates and
//!   pipe-separated plural translations via `brulion-tr`.

#![forbid(unsafe_code)]

pub mod agents;
pub mod chats;
pub mod control;
pub mod host;
pub mod lineage;
pub mod schedules;
pub mod secrets;
pub mod testing;
pub mod titles;
pub mod tools;
