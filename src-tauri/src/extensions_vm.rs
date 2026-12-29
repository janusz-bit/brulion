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

use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use brulion_app_shell::ext_registry::builtin_extension_title;
use brulion_app_shell::protocol::{ShellEvent, ToastTone};
use brulion_app_shell::{
    ExtensionAppOverlayDto, ExtensionContributionDto, ExtensionDestinationDto,
    ExtensionInputRuleDto, ExtensionTagStyleDto, ExtensionViewReplacementDto, GymExercisesParams,
    GymExercisesResult, MAX_PALETTE_COMMANDS, NotificationKind, UiLanguage, note_display_title,
    one_line_label, palette_commands, search_gym_exercises,
};
use brulion_extensions::appapi::{
    Contribution, normalized_theme_color, notebook_setting, notebook_setting_change,
    notebook_setting_rows, notebook_setting_value, notebook_settings,
};
use brulion_extensions::builtin::{builtin_extensions, builtin_for};
use brulion_extensions::events::{ChangeBatch, Origin};
use brulion_extensions::notebookhost::{
    ModuleAllowedFn, NotebookHost, Options as HostOptions, SeenPages,
};
use brulion_extensions::pageextension::{
    PageExtension, extension_code, extension_id, is_extension_page, read_page_extension,
};
use brulion_extensions::reactions::{Hook, Reactions, Step, Turn, page_event};
use brulion_extensions::themepage::is_theme_page;
use brulion_extensions::viewtree::{
    self, CardPart, ChartKind, CheckState, Control, Line, LineContent, MenuItem, Target, TextSize,
    check_state_name, day_state_name, parse_view, tone_name,
};
use brulion_extensions::{
    CallResult, Engine, Extension, Host, Limits, Status, TimerSpec, Variant, VariantExt,
    VariantMap, ViewInfo, vtext,
};
use brulion_index::resolve::NameTable;
use brulion_index::{Links, SharedPath, VaultIndex, reads_text};
use brulion_markdown::types::NoteMode;
use brulion_notebook::{dialect_config, index_file, vault_config_json};
use brulion_qtjson::{Object as StoreObject, Value as StoreValue};
#[cfg(target_os = "android")]
use brulion_reminders::native_id_for;
use brulion_text::fold_key;
use brulion_util::paths as vault_paths;
use brulion_util::strings::utf16_len;
use brulion_vault::config::{
    VAULT_CONFIG_PATH, VaultConfig, apply_flashcards_config, is_usable_journal_format,
    parse_vault_config,
};
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultEvent, VaultFs};
use brulion_wasm_plugins::{
    MAX_WASM_BYTES, WasmEngine, WasmLimits, WasmPayloadSource, WasmPlugin, builtin_wasm_plugin,
    is_wasm_plugin_page, read_wasm_plugin_page, wasm_plugin_hash,
};
use jiff::civil::Time;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::sync::oneshot;

use crate::ai::effective_model_for;
use crate::backend::AppBackend;
#[cfg(test)]
use crate::extension_timers::MAX_NOTIFICATIONS_PER_HOUR;
use crate::extension_timers::{
    DEFAULT_TIMER_ID, EXTENSION_NOTIFY_EVENT, EXTENSION_TIMERS_EVENT, EndedExtensionTimer,
    ExtNotificationEventDto, ExtTimerEndedDto, ExtTimersEventDto, ExtensionNotifyLimiter,
    ExtensionTimerManager, TIMERS_KEY, TimerArmRequest, build_arm_request,
    resolve_notify_page_path, timer_notification_id,
};
use crate::extensions_ai::{AiTicket, MODEL_TIME, model_answer, refusal};
use crate::ipc_server::{
    IpcRuntime, ParsedNavigate, app_dispatch_back, app_dispatch_backend_rpc, app_dispatch_navigate,
    app_dispatch_open, app_dispatch_run_command, app_dispatch_toast, collect_palette_commands,
    parse_ipc_image_command, parse_navigate_params, resolve_command_id,
};
use crate::local_ai::{ModelKind, models_dir_for, resolve_local_model};
use crate::paths::{AiProviderKind, PersistedAiConfig, normalize_root_str, validate_root};
use crate::reactions::{
    News, ReactionFeed, Stopped, VmReport, WindowRoute, chain_stopped, stopped, taken_off,
    too_many_at_once, written_in_turns,
};
use crate::rpc::{RpcError, SHELL_EVENT};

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

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

/// One command registered by a loaded extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCommandRefDto {
    pub id: String,
    pub label: String,
}

/// One declarative view registered by a loaded extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionViewRefDto {
    pub id: String,
    pub title: String,
}

/// Runtime metadata for one built-in or vault extension inside the sandboxed Luau VM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionRuntimeDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub builtin: bool,
    /// Whether its code is loaded and may be called: switched on and — for code from the
    /// notebook — approved on this device.
    pub enabled: bool,
    /// "running" | "off" (switched off) | "approval" (waits for approval) | "blocked".
    #[serde(default)]
    pub state: String,
    pub permissions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The commands lists offer (`CommandInfo::is_offered`): not the ones its extension keeps for
    /// itself.
    pub commands: Vec<ExtensionCommandRefDto>,
    pub views: Vec<ExtensionViewRefDto>,
    pub errors: Vec<String>,
    /// The events it reacts to now (`brulion.on`): none once its reactions were stopped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hooks: Vec<String>,
    /// Its reactions were stopped on this device: "writes", "model" or "answers" ([`Stopped`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reactions_stopped: Option<String>,
    /// Loaded for this run of the app over the remote control (`brulion-cli app load`): who sent
    /// it. It has no switch and no approval; `ext_vm_unload_live` takes it out again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<String>,
}

/// Result of `ext_vm_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtVmListDto {
    pub available: bool,
    pub vm_version: String,
    pub extensions: Vec<ExtensionRuntimeDto>,
    pub active_vault_path: Option<String>,
}

/// Timer event emitted by an extension (e.g. Gym Log rest timer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtTimerDto {
    pub extension_id: String,
    pub seconds: i64,
    pub label: String,
    pub message: String,
}

/// One metric item inside `ExtNodeDto::Stats`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtStatDto {
    pub label: String,
    pub value: String,
    pub tone: String,
}

/// One selectable option inside `ExtNodeDto::Select`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtSelectOptionDto {
    pub label: String,
    pub value: JsonValue,
}

/// Target invoked by a menu item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ExtMenuTargetDto {
    #[serde(rename_all = "camelCase")]
    Action {
        action_id: String,
        payload: JsonValue,
    },
    #[serde(rename_all = "camelCase")]
    View { view_id: String, params: JsonValue },
    #[serde(rename_all = "camelCase")]
    Command { command_id: String },
    #[serde(rename_all = "camelCase")]
    Page { page: String, line: i64 },
    #[serde(rename_all = "camelCase")]
    Journal { date: String },
}

/// One item in a contextual dropdown menu (`ExtNodeDto::Menu` or checkbox menu).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtMenuItemDto {
    pub label: String,
    pub icon: String,
    pub target: ExtMenuTargetDto,
}

/// One tab inside `ExtNodeDto::Tabs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtTabItemDto {
    pub label: String,
    pub icon: String,
    pub view_id: String,
    pub params: JsonValue,
    pub selected: bool,
}

/// One directional step inside `ExtNodeDto::Pager`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtPagerStepDto {
    pub label: String,
    pub view_id: String,
    pub params: JsonValue,
}

/// One cell inside `ExtNodeDto::Heatmap`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtHeatCellDto {
    pub level: i64,
    pub text: String,
}

/// One row inside `ExtNodeDto::Heatmap`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtHeatmapRowDto {
    pub label: String,
    pub note: String,
    pub cells: Vec<ExtHeatCellDto>,
}

/// One series inside `ExtNodeDto::Chart`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtChartSeriesDto {
    pub name: String,
    pub values: Vec<Option<f64>>,
}

/// One day cell inside `ExtNodeDto::Month`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtMonthDayDto {
    pub date: String,
    pub day: i64,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<JsonValue>,
    pub menu: Vec<ExtMenuItemDto>,
}

/// One image item inside `ExtNodeDto::Pictures`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtPictureDto {
    pub src: String,
    pub alt: String,
    pub caption: String,
    pub web: bool,
    pub host: String,
}

/// Declarative AST node serialized from `brulion_extensions::viewtree` for safe pure-React
/// rendering (zero raw HTML).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ExtNodeDto {
    #[serde(rename_all = "camelCase")]
    Stack {
        children: Vec<ExtNodeDto>,
    },
    #[serde(rename_all = "camelCase")]
    Card {
        children: Vec<ExtNodeDto>,
    },
    #[serde(rename_all = "camelCase")]
    Row {
        children: Vec<ExtNodeDto>,
        bare: bool,
    },
    #[serde(rename_all = "camelCase")]
    Grid {
        columns: usize,
        children: Vec<ExtNodeDto>,
    },
    #[serde(rename_all = "camelCase")]
    Header {
        title: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        button: Option<Box<ExtNodeDto>>,
    },
    #[serde(rename_all = "camelCase")]
    Tabs {
        label: String,
        selected: String,
        items: Vec<ExtTabItemDto>,
    },
    #[serde(rename_all = "camelCase")]
    Pager {
        title: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        previous: Option<Box<ExtPagerStepDto>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        next: Option<Box<ExtPagerStepDto>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        reset: Option<Box<ExtPagerStepDto>>,
    },
    #[serde(rename_all = "camelCase")]
    Heading {
        text: String,
        level: u8,
    },
    #[serde(rename_all = "camelCase")]
    Text {
        text: String,
        icon: String,
        tone: String,
        muted: bool,
    },
    #[serde(rename_all = "camelCase")]
    Markdown {
        text: String,
        size: String,
        center: bool,
        muted: bool,
    },
    #[serde(rename_all = "camelCase")]
    Stats {
        items: Vec<ExtStatDto>,
    },
    #[serde(rename_all = "camelCase")]
    Button {
        label: String,
        action_id: String,
        payload: JsonValue,
        primary: bool,
        tone: String,
        icon: String,
        hint: String,
        key: String,
    },
    #[serde(rename_all = "camelCase")]
    OpenView {
        label: String,
        view_id: String,
        params: JsonValue,
        primary: bool,
        tone: String,
        icon: String,
        styled: bool,
    },
    #[serde(rename_all = "camelCase")]
    RunCommand {
        label: String,
        command_id: String,
        icon: String,
    },
    #[serde(rename_all = "camelCase")]
    Link {
        label: String,
        page: String,
        line: i64,
    },
    #[serde(rename_all = "camelCase")]
    Menu {
        label: String,
        items: Vec<ExtMenuItemDto>,
    },
    #[serde(rename_all = "camelCase")]
    Checkbox {
        label: String,
        checked: bool,
        state: String,
        action_id: String,
        payload: JsonValue,
        menu: Vec<ExtMenuItemDto>,
    },
    #[serde(rename_all = "camelCase")]
    Stepper {
        value: f64,
        step: f64,
        unit: String,
        action_id: String,
        payload: JsonValue,
    },
    #[serde(rename_all = "camelCase")]
    Input {
        label: String,
        value: String,
        placeholder: String,
        submit: String,
        multiline: bool,
        keep: bool,
        action_id: String,
        payload: JsonValue,
    },
    #[serde(rename_all = "camelCase")]
    Select {
        label: String,
        selected: i64,
        options: Vec<ExtSelectOptionDto>,
        action_id: String,
        payload: JsonValue,
    },
    #[serde(rename_all = "camelCase")]
    Slider {
        label: String,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        unit: String,
        action_id: String,
        payload: JsonValue,
    },
    #[serde(rename_all = "camelCase")]
    Date {
        label: String,
        value: String,
        action_id: String,
        payload: JsonValue,
    },
    #[serde(rename_all = "camelCase")]
    Toggle {
        label: String,
        on: bool,
        action_id: String,
        payload: JsonValue,
    },
    #[serde(rename_all = "camelCase")]
    Progress {
        label: String,
        value: f64,
        max: f64,
        tone: String,
    },
    #[serde(rename_all = "camelCase")]
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    #[serde(rename_all = "camelCase")]
    Heatmap {
        label: String,
        columns: Vec<String>,
        rows: Vec<ExtHeatmapRowDto>,
        notes: bool,
    },
    #[serde(rename_all = "camelCase")]
    Chart {
        kind: String,
        title: String,
        labels: Vec<String>,
        series: Vec<ExtChartSeriesDto>,
    },
    #[serde(rename_all = "camelCase")]
    Month {
        month: String,
        label: String,
        days: Vec<ExtMonthDayDto>,
    },
    #[serde(rename_all = "camelCase")]
    Pictures {
        label: String,
        items: Vec<ExtPictureDto>,
    },
    #[serde(rename_all = "camelCase")]
    Timer {
        stop_label: String,
    },
    #[serde(rename_all = "camelCase")]
    Badge {
        label: String,
        tone: String,
    },
    #[serde(rename_all = "camelCase")]
    List {
        items: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Alert {
        title: String,
        text: String,
        tone: String,
    },
    Divider,
    #[serde(rename_all = "camelCase")]
    Empty {
        title: String,
        text: String,
        icon: String,
    },
}

/// Result of `ext_vm_render_view`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtViewResultDto {
    pub extension_id: String,
    pub view_id: String,
    pub title: String,
    pub root: ExtNodeDto,
    pub logs: Vec<String>,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timer: Option<ExtTimerDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One field in a suspended `brulion.form(...)` prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtQuestionFieldDto {
    pub key: String,
    pub label: String,
    pub kind: String,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub text_value: String,
    #[serde(default)]
    pub number_value: f64,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
}

/// Interactive prompt returned when a native Luau or WASM extension suspends on
/// `brulion.ask`, `brulion.choose`, or `brulion.form`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtSuspendedQuestionDto {
    pub serial: i64,
    pub kind: String,
    pub extension_id: String,
    pub extension_title: String,
    pub title: String,
    #[serde(default)]
    pub details: String,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub default_value: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub fields: Vec<ExtQuestionFieldDto>,
    pub is_wasm: bool,
}

/// Result of `ext_vm_dispatch_action`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtActionResultDto {
    pub ok: bool,
    pub view: ExtViewResultDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toast: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toast_tone: Option<String>,
    pub mutated_paths: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<ExtSuspendedQuestionDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip)]
    pub(crate) app_actions: Vec<PendingAppAction>,
}

/// Result of `ext_vm_run_command`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtCommandResultDto {
    pub ok: bool,
    pub output: String,
    pub value: JsonValue,
    pub logs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toast: Option<String>,
    /// The message's `tone` ("success", "warning", "error"; else plain information).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toast_tone: Option<String>,
    /// The page the message's button opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_page: Option<String>,
    pub mutated_paths: Vec<String>,
    pub elapsed_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<ExtSuspendedQuestionDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip)]
    pub(crate) app_actions: Vec<PendingAppAction>,
}

/// Result of `ext_vm_eval_console`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtConsoleResultDto {
    pub ok: bool,
    pub status: String,
    pub output: String,
    pub value: JsonValue,
    pub logs: Vec<String>,
    pub elapsed_ms: u64,
    pub mutated_paths: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip)]
    pub(crate) app_actions: Vec<PendingAppAction>,
}

/// Result of `ext_vm_eval_macro` (evaluates `{{ext:id/name args}}` inside the live Luau/WASM VM).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtMacroEvalResultDto {
    pub ok: bool,
    pub text: String,
    /// `"ok" | "off" | "error" | "unknown"`
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One numbered line captured in the Luau console ring buffer (`app console`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtConsoleLineDto {
    pub n: u64,
    pub kind: String,
    pub text: String,
    pub source: String,
}

/// Paginated slice of the Luau console ring buffer (`app console --since N --limit M`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtConsoleHistoryDto {
    pub lines: Vec<ExtConsoleLineDto>,
    pub next: u64,
    pub first: u64,
    pub last: u64,
}

/// Summary of one live-loaded IPC extension (`app extensions` -> `live`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveExtensionInfoDto {
    pub id: String,
    pub title: String,
    pub who: String,
    pub permissions: Vec<String>,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Snapshot of a live extension specification kept for `revert` restoration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveExtensionSnapshot {
    pub id: String,
    pub title: String,
    pub source: String,
    pub permissions: Vec<String>,
    pub who: String,
}

/// Result of loading a live Luau extension via `app load`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveLoadResultDto {
    pub ok: bool,
    pub id: String,
    pub title: String,
    pub replaced: bool,
    pub commands: Vec<String>,
    pub views: Vec<String>,
    pub hooks: Vec<String>,
    pub contributions: usize,
    pub permissions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_rules: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag_styles: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_views: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
}

/// Combined outcome of loading a live Luau extension (result, previous live snapshot for revert,
/// and updated host overlay).
#[derive(Debug, Clone)]
pub struct LiveLoadOutcome {
    pub result: LiveLoadResultDto,
    pub previous: Option<LiveExtensionSnapshot>,
    pub overlay: ExtensionAppOverlayDto,
}

/// Result of unloading a live Luau extension via `app unload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveUnloadResultDto {
    pub id: String,
    pub unloaded: bool,
    pub live: Vec<String>,
}

/// Result of reloading all vault/built-in extensions while keeping live extensions via `app reload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveReloadResultDto {
    pub reloaded: usize,
    pub live: Vec<String>,
}

/// Extracts a 1-based source line number from a Luau compiler/runtime error string
/// (e.g. `[string "licznik"]:12: ...` or `console:3: ...`).
pub fn parse_luau_error_line(error: &str) -> Option<i64> {
    let bytes = error.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b':' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > start
                && end < bytes.len()
                && bytes[end] == b':'
                && let Ok(line) = error[start..end].parse::<i64>()
                && line > 0
            {
                return Some(line);
            }
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------
// Conversion helpers (`Variant` <-> `serde_json::Value` & `viewtree` -> `ExtNodeDto`)
// ---------------------------------------------------------------------------

fn normalize_locale(raw: Option<&str>) -> String {
    match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some(s) if s.starts_with("pl") => "pl".to_owned(),
        Some(s) if s.starts_with("de") => "de".to_owned(),
        Some(s) if s.starts_with("en") => "en".to_owned(),
        _ => "pl".to_owned(),
    }
}

fn elapsed_ms_since(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn variant_to_serde_json(value: &Variant) -> JsonValue {
    match value {
        Variant::Null => JsonValue::Null,
        Variant::Bool(b) => JsonValue::Bool(*b),
        Variant::Int(n) => JsonValue::Number((*n).into()),
        Variant::Double(d) => {
            serde_json::Number::from_f64(*d).map_or(JsonValue::Null, JsonValue::Number)
        }
        Variant::String(s) => JsonValue::String(s.clone()),
        Variant::StringList(items) => {
            JsonValue::Array(items.iter().map(|s| JsonValue::String(s.clone())).collect())
        }
        Variant::List(items) => JsonValue::Array(items.iter().map(variant_to_serde_json).collect()),
        Variant::Map(map) => {
            let mut obj = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                obj.insert(k.clone(), variant_to_serde_json(v));
            }
            JsonValue::Object(obj)
        }
        Variant::Date(_) | Variant::DateTime(_) => JsonValue::String(value.to_qstring()),
    }
}

fn variant_map_to_serde_json(map: &VariantMap) -> JsonValue {
    let mut obj = serde_json::Map::with_capacity(map.len());
    for (k, v) in map {
        obj.insert(k.clone(), variant_to_serde_json(v));
    }
    JsonValue::Object(obj)
}

fn serde_json_to_variant(value: &JsonValue) -> Variant {
    match value {
        JsonValue::Null => Variant::Null,
        JsonValue::Bool(b) => Variant::Bool(*b),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Variant::Int(i)
            } else if let Some(u) = n.as_u64() {
                i64::try_from(u).map_or_else(|_| Variant::Double(u as f64), Variant::Int)
            } else {
                Variant::Double(n.as_f64().unwrap_or(0.0))
            }
        }
        JsonValue::String(s) => Variant::String(s.clone()),
        JsonValue::Array(items) => Variant::List(items.iter().map(serde_json_to_variant).collect()),
        JsonValue::Object(map) => {
            let mut out = VariantMap::new();
            for (k, v) in map {
                out.insert(k.clone(), serde_json_to_variant(v));
            }
            Variant::Map(out)
        }
    }
}

fn json_object_into_variant_map(value: Option<&JsonValue>, out: &mut VariantMap) {
    if let Some(JsonValue::Object(map)) = value {
        for (k, v) in map {
            out.insert(k.clone(), serde_json_to_variant(v));
        }
    }
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

fn format_variant_output(value: &Variant) -> String {
    let raw = match value {
        Variant::Null => "nil".to_owned(),
        Variant::Bool(b) => {
            if *b {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        Variant::Int(n) => n.to_string(),
        Variant::Double(_) | Variant::Date(_) | Variant::DateTime(_) => value.to_qstring(),
        Variant::String(s) => s.clone(),
        Variant::StringList(_) | Variant::List(_) | Variant::Map(_) => {
            let json = variant_to_serde_json(value);
            serde_json::to_string_pretty(&json).unwrap_or_else(|_| json.to_string())
        }
    };
    truncate_utf8(&raw, MAX_OUTPUT_BYTES)
}

fn convert_menu_item(item: &MenuItem) -> ExtMenuItemDto {
    let target = match &item.target {
        Target::Action(action) => ExtMenuTargetDto::Action {
            action_id: action.name.clone(),
            payload: variant_map_to_serde_json(&action.args),
        },
        Target::View(open) => ExtMenuTargetDto::View {
            view_id: open.view.clone(),
            params: variant_map_to_serde_json(&open.params),
        },
        Target::Command(cmd) => ExtMenuTargetDto::Command {
            command_id: cmd.command.clone(),
        },
        Target::Page(page) => ExtMenuTargetDto::Page {
            page: page.page.clone(),
            line: page.line,
        },
        Target::Journal(journal) => ExtMenuTargetDto::Journal {
            date: journal.date.clone(),
        },
    };
    ExtMenuItemDto {
        label: item.label.clone(),
        icon: viewtree::menu_icon(item),
        target,
    }
}

fn convert_control(control: &Control) -> ExtNodeDto {
    match control {
        Control::Check(c) => ExtNodeDto::Checkbox {
            label: c.label.clone(),
            checked: c.state == CheckState::Done,
            state: check_state_name(c.state).to_owned(),
            action_id: c.action.name.clone(),
            payload: variant_map_to_serde_json(&c.action.args),
            menu: c.menu.iter().map(convert_menu_item).collect(),
        },
        Control::Stepper(s) => ExtNodeDto::Stepper {
            value: s.value,
            step: s.step,
            unit: s.unit.clone(),
            action_id: s.action.name.clone(),
            payload: variant_map_to_serde_json(&s.action.args),
        },
        Control::Text(t) => ExtNodeDto::Text {
            text: t.text.clone(),
            icon: t.icon.clone(),
            tone: tone_name(t.tone).to_owned(),
            muted: t.muted,
        },
        Control::Link(l) => ExtNodeDto::Link {
            label: if l.label.is_empty() {
                l.target.page.clone()
            } else {
                l.label.clone()
            },
            page: l.target.page.clone(),
            line: l.target.line,
        },
        Control::Button(b) => ExtNodeDto::Button {
            label: b.label.clone(),
            action_id: b.action.name.clone(),
            payload: variant_map_to_serde_json(&b.action.args),
            primary: b.look.primary,
            tone: tone_name(b.look.tone).to_owned(),
            icon: b.look.icon.clone(),
            hint: b.look.hint.clone(),
            key: b.look.key.clone(),
        },
        Control::Open(o) => ExtNodeDto::OpenView {
            label: o.label.clone(),
            view_id: o.target.view.clone(),
            params: variant_map_to_serde_json(&o.target.params),
            primary: o.look.primary,
            tone: tone_name(o.look.tone).to_owned(),
            icon: o.look.icon.clone(),
            styled: o.styled,
        },
        Control::Run(r) => ExtNodeDto::RunCommand {
            label: r.label.clone(),
            command_id: r.target.command.clone(),
            icon: r.icon.clone(),
        },
        Control::MenuButton(m) => ExtNodeDto::Menu {
            label: m.label.clone(),
            items: m.items.iter().map(convert_menu_item).collect(),
        },
        Control::Input(i) => ExtNodeDto::Input {
            label: i.label.clone(),
            value: i.value.clone(),
            placeholder: i.placeholder.clone(),
            submit: i.submit.clone(),
            multiline: i.multiline,
            keep: i.keep,
            action_id: i.action.name.clone(),
            payload: variant_map_to_serde_json(&i.action.args),
        },
        Control::Select(s) => ExtNodeDto::Select {
            label: s.label.clone(),
            selected: s.selected,
            options: s
                .options
                .iter()
                .map(|o| ExtSelectOptionDto {
                    label: o.label.clone(),
                    value: variant_to_serde_json(&o.value),
                })
                .collect(),
            action_id: s.action.name.clone(),
            payload: variant_map_to_serde_json(&s.action.args),
        },
        Control::Slider(s) => ExtNodeDto::Slider {
            label: s.label.clone(),
            value: s.value,
            min: s.min,
            max: s.max,
            step: s.step,
            unit: s.unit.clone(),
            action_id: s.action.name.clone(),
            payload: variant_map_to_serde_json(&s.action.args),
        },
        Control::DateField(d) => ExtNodeDto::Date {
            label: d.label.clone(),
            value: d.value.clone(),
            action_id: d.action.name.clone(),
            payload: variant_map_to_serde_json(&d.action.args),
        },
        Control::Toggle(t) => ExtNodeDto::Toggle {
            label: t.label.clone(),
            on: t.on,
            action_id: t.action.name.clone(),
            payload: variant_map_to_serde_json(&t.action.args),
        },
        Control::Progress(p) => ExtNodeDto::Progress {
            label: p.label.clone(),
            value: p.value,
            max: p.max,
            tone: tone_name(p.tone).to_owned(),
        },
    }
}

fn convert_lines_slice(lines: &[&LineContent]) -> Vec<ExtNodeDto> {
    let mut out = Vec::new();
    let mut idx = 0;
    while idx < lines.len() {
        match lines[idx] {
            LineContent::TableHead(head) => {
                let mut rows = Vec::new();
                idx += 1;
                while idx < lines.len()
                    && let LineContent::TableRow(row) = lines[idx]
                {
                    rows.push(row.cells.clone());
                    idx += 1;
                }
                out.push(ExtNodeDto::Table {
                    columns: head.cells.clone(),
                    rows,
                });
            }
            LineContent::TableRow(row) => {
                out.push(ExtNodeDto::Table {
                    columns: Vec::new(),
                    rows: vec![row.cells.clone()],
                });
                idx += 1;
            }
            LineContent::HeatmapHead(head) => {
                let mut rows = Vec::new();
                idx += 1;
                while idx < lines.len()
                    && let LineContent::HeatmapRow(row) = lines[idx]
                {
                    rows.push(ExtHeatmapRowDto {
                        label: row.label.clone(),
                        note: row.note.clone(),
                        cells: row
                            .cells
                            .iter()
                            .map(|c| ExtHeatCellDto {
                                level: c.level,
                                text: c.text.clone(),
                            })
                            .collect(),
                    });
                    idx += 1;
                }
                out.push(ExtNodeDto::Heatmap {
                    label: head.label.clone(),
                    columns: head.columns.clone(),
                    rows,
                    notes: head.notes,
                });
            }
            LineContent::HeatmapRow(row) => {
                out.push(ExtNodeDto::Heatmap {
                    label: String::new(),
                    columns: Vec::new(),
                    rows: vec![ExtHeatmapRowDto {
                        label: row.label.clone(),
                        note: row.note.clone(),
                        cells: row
                            .cells
                            .iter()
                            .map(|c| ExtHeatCellDto {
                                level: c.level,
                                text: c.text.clone(),
                            })
                            .collect(),
                    }],
                    notes: row.notes,
                });
                idx += 1;
            }
            other => {
                out.push(convert_single_line(other));
                idx += 1;
            }
        }
    }
    out
}

fn convert_single_line(content: &LineContent) -> ExtNodeDto {
    match content {
        LineContent::Heading(h) => ExtNodeDto::Heading {
            text: h.text.clone(),
            level: 2,
        },
        LineContent::Text(t) => ExtNodeDto::Text {
            text: t.text.clone(),
            icon: t.icon.clone(),
            tone: tone_name(t.tone).to_owned(),
            muted: t.muted,
        },
        LineContent::Empty(e) => ExtNodeDto::Empty {
            title: e.title.clone(),
            text: e.text.clone(),
            icon: e.icon.clone(),
        },
        LineContent::Markdown(m) => ExtNodeDto::Markdown {
            text: m.text.clone(),
            size: match m.size {
                TextSize::Normal => "normal".to_owned(),
                TextSize::Large => "large".to_owned(),
                TextSize::Small => "small".to_owned(),
            },
            center: m.center,
            muted: m.muted,
        },
        LineContent::Stats(s) => ExtNodeDto::Stats {
            items: s
                .items
                .iter()
                .map(|st| ExtStatDto {
                    label: st.label.clone(),
                    value: st.value.clone(),
                    tone: tone_name(st.tone).to_owned(),
                })
                .collect(),
        },
        LineContent::Divider(_) => ExtNodeDto::Divider,
        LineContent::Link(l) => ExtNodeDto::Link {
            label: if l.label.is_empty() {
                l.target.page.clone()
            } else {
                l.label.clone()
            },
            page: l.target.page.clone(),
            line: l.target.line,
        },
        LineContent::Button(b) => ExtNodeDto::Button {
            label: b.label.clone(),
            action_id: b.action.name.clone(),
            payload: variant_map_to_serde_json(&b.action.args),
            primary: b.look.primary,
            tone: tone_name(b.look.tone).to_owned(),
            icon: b.look.icon.clone(),
            hint: b.look.hint.clone(),
            key: b.look.key.clone(),
        },
        LineContent::Open(o) => ExtNodeDto::OpenView {
            label: o.label.clone(),
            view_id: o.target.view.clone(),
            params: variant_map_to_serde_json(&o.target.params),
            primary: o.look.primary,
            tone: tone_name(o.look.tone).to_owned(),
            icon: o.look.icon.clone(),
            styled: o.styled,
        },
        LineContent::Run(r) => ExtNodeDto::RunCommand {
            label: r.label.clone(),
            command_id: r.target.command.clone(),
            icon: r.icon.clone(),
        },
        LineContent::MenuButton(m) => ExtNodeDto::Menu {
            label: m.label.clone(),
            items: m.items.iter().map(convert_menu_item).collect(),
        },
        LineContent::Row(r) => ExtNodeDto::Row {
            children: r.controls.iter().map(convert_control).collect(),
            bare: r.bare,
        },
        LineContent::Month(m) => ExtNodeDto::Month {
            month: m.month.clone(),
            label: m.label.clone(),
            days: m
                .days
                .iter()
                .map(|d| ExtMonthDayDto {
                    date: d.date.clone(),
                    day: d.day,
                    state: day_state_name(d.state).to_owned(),
                    action_id: d.action.as_ref().map(|a| a.name.clone()),
                    payload: d
                        .action
                        .as_ref()
                        .map(|a| variant_map_to_serde_json(&a.args)),
                    menu: d.menu.iter().map(convert_menu_item).collect(),
                })
                .collect(),
        },
        LineContent::Chart(c) => ExtNodeDto::Chart {
            kind: match c.kind {
                ChartKind::Line => "line".to_owned(),
                ChartKind::Bar => "bar".to_owned(),
            },
            title: c.title.clone(),
            labels: c.labels.clone(),
            series: c
                .series
                .iter()
                .map(|s| ExtChartSeriesDto {
                    name: s.name.clone(),
                    values: s.values.clone(),
                })
                .collect(),
        },
        LineContent::Pictures(p) => ExtNodeDto::Pictures {
            label: p.label.clone(),
            items: p
                .items
                .iter()
                .map(|pic| ExtPictureDto {
                    src: pic.src.clone(),
                    alt: pic.alt.clone(),
                    caption: pic.caption.clone(),
                    web: pic.web,
                    host: pic.host.clone(),
                })
                .collect(),
        },
        LineContent::Header(h) => ExtNodeDto::Header {
            title: h.title.clone(),
            text: h.text.clone(),
            button: h.button.as_ref().map(|b| Box::new(convert_control(b))),
        },
        LineContent::Tabs(t) => ExtNodeDto::Tabs {
            label: t.label.clone(),
            selected: t.selected.clone(),
            items: t
                .items
                .iter()
                .map(|item| ExtTabItemDto {
                    label: item.label.clone(),
                    icon: item.icon.clone(),
                    view_id: item.target.view.clone(),
                    params: variant_map_to_serde_json(&item.target.params),
                    selected: item.selected,
                })
                .collect(),
        },
        LineContent::Timer(t) => ExtNodeDto::Timer {
            stop_label: t.stop.clone(),
        },
        LineContent::Pager(p) => ExtNodeDto::Pager {
            title: p.title.clone(),
            previous: p.previous.as_ref().map(|s| {
                Box::new(ExtPagerStepDto {
                    label: s.label.clone(),
                    view_id: s.target.view.clone(),
                    params: variant_map_to_serde_json(&s.target.params),
                })
            }),
            next: p.next.as_ref().map(|s| {
                Box::new(ExtPagerStepDto {
                    label: s.label.clone(),
                    view_id: s.target.view.clone(),
                    params: variant_map_to_serde_json(&s.target.params),
                })
            }),
            reset: p.reset.as_ref().map(|s| {
                Box::new(ExtPagerStepDto {
                    label: s.label.clone(),
                    view_id: s.target.view.clone(),
                    params: variant_map_to_serde_json(&s.target.params),
                })
            }),
        },
        LineContent::TableHead(_)
        | LineContent::TableRow(_)
        | LineContent::HeatmapHead(_)
        | LineContent::HeatmapRow(_) => ExtNodeDto::Divider,
    }
}

/// Converts a parsed `viewtree::Line` list into a nested `ExtNodeDto::Stack`, reconstructing
/// `Card`, `Table`, and `Heatmap` groupings cleanly.
fn view_lines_to_ast(lines: &[Line]) -> ExtNodeDto {
    let mut children: Vec<ExtNodeDto> = Vec::new();
    let mut plain_run: Vec<&LineContent> = Vec::new();
    let mut card_run: Vec<&LineContent> = Vec::new();

    let flush_plain = |run: &mut Vec<&LineContent>, out: &mut Vec<ExtNodeDto>| {
        if !run.is_empty() {
            out.extend(convert_lines_slice(run));
            run.clear();
        }
    };
    let flush_card = |run: &mut Vec<&LineContent>, out: &mut Vec<ExtNodeDto>| {
        if !run.is_empty() {
            out.push(ExtNodeDto::Card {
                children: convert_lines_slice(run),
            });
            run.clear();
        }
    };

    for line in lines {
        match line.card {
            CardPart::None => {
                flush_card(&mut card_run, &mut children);
                plain_run.push(&line.content);
            }
            CardPart::Only => {
                flush_plain(&mut plain_run, &mut children);
                flush_card(&mut card_run, &mut children);
                let content_ref = &line.content;
                let inner = convert_lines_slice(std::slice::from_ref(&content_ref));
                children.push(ExtNodeDto::Card { children: inner });
            }
            CardPart::First => {
                flush_plain(&mut plain_run, &mut children);
                flush_card(&mut card_run, &mut children);
                card_run.push(&line.content);
            }
            CardPart::Middle => {
                flush_plain(&mut plain_run, &mut children);
                card_run.push(&line.content);
            }
            CardPart::Last => {
                flush_plain(&mut plain_run, &mut children);
                card_run.push(&line.content);
                flush_card(&mut card_run, &mut children);
            }
        }
    }
    flush_plain(&mut plain_run, &mut children);
    flush_card(&mut card_run, &mut children);

    ExtNodeDto::Stack { children }
}

fn extract_view_title(root: &ExtNodeDto, fallback: &str) -> String {
    if let ExtNodeDto::Stack { children } = root {
        for child in children {
            match child {
                ExtNodeDto::Header { title, .. } if !title.trim().is_empty() => {
                    return title.clone();
                }
                ExtNodeDto::Heading { text, .. } if !text.trim().is_empty() => {
                    return text.clone();
                }
                _ => {}
            }
        }
    }
    fallback.to_owned()
}

// ---------------------------------------------------------------------------
// Localized labels for built-in extensions and views
// ---------------------------------------------------------------------------

/// A built-in extension's name in the interface's language, from the one table of the built-in
/// titles (`brulion-app-shell`'s `builtin_extension_title`): the list of extensions says what the
/// sidebar, the settings and the extension's own page say.
fn builtin_name(id: &str, locale: &str) -> String {
    let lang = match locale {
        "pl" => UiLanguage::Pl,
        "de" => UiLanguage::De,
        _ => UiLanguage::En,
    };
    builtin_extension_title(id, lang)
}

fn builtin_description(id: &str, locale: &str) -> String {
    match (id, locale) {
        ("silownia", "pl") => {
            "Dziennik siłowni, plany treningowe, progresja, objętość, waga i katalog 879 ćwiczeń."
                .to_owned()
        }
        ("silownia", "de") => {
            "Trainingslogbuch, Pläne, Fortschritt, Volumen, Körpergewicht und 879 Übungen."
                .to_owned()
        }
        ("silownia", _) => {
            "Gym workout log, training plans, progress charts, weekly volume, body weight, and 879 exercises."
                .to_owned()
        }
        ("nawyki", "pl") => {
            "Śledzenie nawyków w dzienniku, widok miesiąca i serie dni.".to_owned()
        }
        ("nawyki", "de") => {
            "Gewohnheitstracker im Tagebuch, Monatsansicht und Serien.".to_owned()
        }
        ("nawyki", _) => {
            "Daily habit tracking in journal notes, monthly grid, and streaks.".to_owned()
        }
        ("fiszki", "pl") => {
            "Powtórki rozłożone w czasie FSRS-6 dla fiszek i notatek z notesu.".to_owned()
        }
        ("fiszki", "de") => {
            "FSRS-6 Lernkarten-Wiederholung aus Notizbuch-Seiten.".to_owned()
        }
        ("fiszki", _) => {
            "FSRS-6 spaced-repetition flashcards and note reviews extracted from your vault."
                .to_owned()
        }
        ("asystent", "pl") => {
            "Wbudowany asystent AI notesu z narzędziami do czytania i pisania notatek.".to_owned()
        }
        ("asystent", "de") => {
            "Integrierter KI-Assistent mit Lese- und Schreibwerkzeugen für das Notizbuch.".to_owned()
        }
        ("asystent", _) => {
            "Built-in notebook AI assistant with tools for reading and editing notes.".to_owned()
        }
        _ => String::new(),
    }
}

fn localized_view_title(ext_id: &str, view: &ViewInfo, locale: &str) -> String {
    if !view.label.trim().is_empty() {
        return view.label.clone();
    }
    match (ext_id, view.name.as_str(), locale) {
        ("silownia", "today", "pl") => "Dziś".to_owned(),
        ("silownia", "today", "de") => "Heute".to_owned(),
        ("silownia", "today", _) => "Today".to_owned(),
        ("silownia", "progress", "pl") => "Postęp".to_owned(),
        ("silownia", "progress", "de") => "Fortschritt".to_owned(),
        ("silownia", "progress", _) => "Progress".to_owned(),
        ("silownia", "volume", "pl") => "Objętość".to_owned(),
        ("silownia", "volume", "de") => "Volumen".to_owned(),
        ("silownia", "volume", _) => "Volume".to_owned(),
        ("silownia", "weight", "pl") => "Waga".to_owned(),
        ("silownia", "weight", "de") => "Gewicht".to_owned(),
        ("silownia", "weight", _) => "Weight".to_owned(),
        ("silownia", "catalog", "pl") => "Katalog ćwiczeń".to_owned(),
        ("silownia", "catalog", "de") => "Übungskatalog".to_owned(),
        ("silownia", "catalog", _) => "Exercise Catalog".to_owned(),
        ("silownia", "exercise", "pl") => "Ćwiczenie".to_owned(),
        ("silownia", "exercise", "de") => "Übung".to_owned(),
        ("silownia", "exercise", _) => "Exercise".to_owned(),
        ("nawyki", "month", "pl") => "Miesiąc".to_owned(),
        ("nawyki", "month", "de") => "Monat".to_owned(),
        ("nawyki", "month", _) => "Month".to_owned(),
        ("nawyki", "dzien", "pl") => "Dziś".to_owned(),
        ("nawyki", "dzien", "de") => "Heute".to_owned(),
        ("nawyki", "dzien", _) => "Today".to_owned(),
        ("fiszki", "decks", "pl") => "Talie".to_owned(),
        ("fiszki", "decks", "de") => "Stapel".to_owned(),
        ("fiszki", "decks", _) => "Decks".to_owned(),
        ("fiszki", "review", "pl") => "Powtórka".to_owned(),
        ("fiszki", "review", "de") => "Lernen".to_owned(),
        ("fiszki", "review", _) => "Review".to_owned(),
        ("fiszki", "stats", "pl") => "Statystyki".to_owned(),
        ("fiszki", "stats", "de") => "Statistik".to_owned(),
        ("fiszki", "stats", _) => "Statistics".to_owned(),
        ("fiszki", "notes", "pl") => "Notatki".to_owned(),
        ("fiszki", "notes", "de") => "Notizen".to_owned(),
        ("fiszki", "notes", _) => "Notes".to_owned(),
        _ => view.name.clone(),
    }
}

fn view_sort_priority(ext_id: &str, view_name: &str) -> usize {
    match (ext_id, view_name) {
        ("silownia", "today") => 0,
        ("silownia", "progress") => 1,
        ("silownia", "volume") => 2,
        ("silownia", "weight") => 3,
        ("silownia", "catalog") => 4,
        ("silownia", "exercise") => 5,
        ("nawyki", "month") => 0,
        ("nawyki", "dzien") => 1,
        ("fiszki", "decks") => 0,
        ("fiszki", "review") => 1,
        ("fiszki", "stats") => 2,
        ("fiszki", "notes") => 3,
        _ => 100,
    }
}

fn resolve_view_id(ext_id: &str, requested: Option<&str>, views: &[ViewInfo]) -> Option<String> {
    if let Some(req) = requested.map(str::trim).filter(|s| !s.is_empty())
        && views.iter().any(|v| v.extension == ext_id && v.name == req)
    {
        return Some(req.to_owned());
    }
    let mut matching: Vec<&ViewInfo> = views.iter().filter(|v| v.extension == ext_id).collect();
    matching.sort_by(|a, b| {
        view_sort_priority(ext_id, &a.name)
            .cmp(&view_sort_priority(ext_id, &b.name))
            .then_with(|| a.name.cmp(&b.name))
    });
    matching.first().map(|v| v.name.clone())
}

// ---------------------------------------------------------------------------
// Live `brulion.app` host bridge (state, commands, settings, UI actions)
// ---------------------------------------------------------------------------

/// A UI-moving or deferred `brulion.app` action queued while an extension call runs and executed
/// once the call returns (`docs/EXTENSIONS.md` "The app").
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PendingAppAction {
    Navigate {
        parsed: Box<ParsedNavigate>,
        raw_params: JsonValue,
    },
    Open {
        page: String,
        line: Option<i64>,
        side: bool,
    },
    Back,
    Run {
        raw_id: String,
    },
    Toast {
        extension: String,
        text: String,
        tone: Option<String>,
        button: Option<(String, String)>,
    },
    ToggleBuiltin {
        id: String,
        enabled: bool,
    },
}

#[derive(Debug)]
enum DeviceSettingOutcome {
    NotFound,
    Applied,
    Deferred(PendingAppAction),
}

trait AppHostBridge: Send + Sync {
    fn app_state(&self, locale: &str) -> Result<VariantMap, String>;
    fn app_commands(&self) -> Result<Vec<VariantMap>, String>;
    fn app_device_settings(&self) -> Result<Vec<Variant>, String>;
    fn app_get_device_setting(&self, key: &str) -> Result<Option<Variant>, String>;
    fn app_set_device_setting(
        &self,
        key: &str,
        value: &Variant,
    ) -> Result<DeviceSettingOutcome, String>;
    fn apply_app_actions(&self, actions: Vec<PendingAppAction>) -> Result<(), String>;
    fn is_locked(&self) -> bool;
    fn extension_notifications_enabled(&self) -> bool;
    fn can_deliver_notifications(&self) -> bool;
    /// Delivers a `brulion.notify` notification. Returns `Ok(delivered_os)` when at least one
    /// real surface accepted it (OS notification or open app window), or `Err(reason)` matching
    /// `docs/EXTENSIONS.md` ("Notifications") when nothing could show it.
    fn deliver_extension_notification(
        &self,
        delivery: &ExtNotificationEventDto,
    ) -> Result<bool, String>;
    fn emit_timers_update(&self, event: &ExtTimersEventDto);
    /// Arms a platform alarm for an extension timer; returns `true` only for an exact OS alarm.
    fn arm_platform_timer(&self, req: &TimerArmRequest) -> bool;
    fn cancel_platform_timer(&self, notification_id: &str);
    fn deliver_timer_ended(&self, ended: &EndedExtensionTimer);
}

struct TauriAppHostBridge<R: Runtime>(AppHandle<R>);

fn is_restricted_app_setting(raw_key: &str) -> bool {
    let norm: String = raw_key
        .trim()
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | '.' | '/' | ' '))
        .flat_map(char::to_lowercase)
        .collect();
    if norm.is_empty() {
        return false;
    }
    const EXACT: &[&str] = &[
        "biometricunlock",
        "screensecurity",
        "backgroundlockminutes",
        "encryptionkeytimeoutminutes",
        "applock",
        "applockpin",
        "pin",
        "pinhash",
        "lock",
        "lockpin",
        "encryption",
        "passphrase",
        "recoverykey",
        "encryptionkey",
        "encryptionpassphrase",
        "keyring",
        "secret",
        "secrets",
        "ai",
        "aiprovider",
        "aiapikey",
        "apikey",
        "aiendpoint",
        "aibaseurl",
        "aiurl",
        "aikey",
        "aitoken",
        "aimodel",
        "openaikey",
        "anthropickey",
        "geminikey",
        "openrouterkey",
        "sync",
        "syncaccount",
        "syncaccounts",
        "syncurl",
        "syncusername",
        "syncpassword",
        "synctoken",
        "synckey",
        "webdavurl",
        "webdavusername",
        "webdavpassword",
        "nextcloud",
        "nextcloudurl",
        "nextcloudpassword",
        "githubtoken",
        "caldavurl",
        "caldavusername",
        "caldavpassword",
        "syncthingapikey",
        "syncthingurl",
        "e2eepassphrase",
        "e2eekey",
        "remotecontrol",
        "ipcenabled",
        "ipcsocket",
        "ipctoken",
        "mcp",
        "mcpenabled",
        "mcppassword",
        "mcptoken",
        "acp",
        "acpenabled",
        "acptoken",
        "acphost",
        "webhook",
        "webhooks",
        "automationkey",
        "uripolicy",
        "followsoutsidelinks",
        "webpicturesshown",
        "restrictedmode",
    ];
    if EXACT.contains(&norm.as_str()) {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "applock",
        "biometric",
        "encryptionkey",
        "remotecontrol",
        "syncaccount",
        "syncpassword",
        "synctoken",
        "webdav",
        "caldav",
        "syncthing",
        "e2ee",
        "aiapi",
        "apikey",
        "githubtoken",
        "automationkey",
        "mcppassword",
        "mcptoken",
        "acptoken",
    ];
    PREFIXES.iter().any(|p| norm.starts_with(p))
}

#[allow(clippy::needless_range_loop)]
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        curr[0] = i;
        for j in 1..=b.len() {
            let same = a[i - 1].to_lowercase().eq(b[j - 1].to_lowercase());
            let cost = usize::from(!same);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

fn nearest_name<'a>(
    needle: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let mut best = None;
    let mut best_dist = 4usize;
    for candidate in candidates {
        let d = edit_distance(needle, candidate);
        if d < best_dist {
            best_dist = d;
            best = Some(candidate);
        }
    }
    best
}

fn qt_json_to_variant(val: &StoreValue) -> Variant {
    match val {
        StoreValue::Null | StoreValue::Undefined => Variant::Null,
        StoreValue::Bool(b) => Variant::Bool(*b),
        StoreValue::Integer(n) => Variant::Int(*n),
        StoreValue::Double(d) => Variant::Double(*d),
        StoreValue::String(s) => Variant::String(s.as_str().to_owned()),
        StoreValue::Array(items) => Variant::List(items.iter().map(qt_json_to_variant).collect()),
        StoreValue::Object(obj) => {
            let mut map = VariantMap::new();
            for (k, v) in obj.iter() {
                map.insert(k.as_str().to_owned(), qt_json_to_variant(v));
            }
            Variant::Map(map)
        }
    }
}

fn vault_config_variant_map(config: &VaultConfig) -> VariantMap {
    let obj = vault_config_json(config);
    let mut map = VariantMap::new();
    for (k, v) in obj.iter() {
        map.insert(k.as_str().to_owned(), qt_json_to_variant(v));
    }
    map
}

fn parse_hh_mm(raw: &str) -> Option<(i8, i8)> {
    let (h, m) = raw.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    if !h.bytes().all(|b| b.is_ascii_digit()) || !m.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hh: i8 = h.parse().ok()?;
    let mm: i8 = m.parse().ok()?;
    if (0..=23).contains(&hh) && (0..=59).contains(&mm) {
        Some((hh, mm))
    } else {
        None
    }
}

fn is_valid_periodic_format(key: &str, fmt: &str) -> bool {
    let trimmed = fmt.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return false;
    }
    let probe = serde_json::json!({ key: trimmed }).to_string();
    let parsed = parse_vault_config(probe.as_bytes());
    parsed.warnings.is_empty()
}

fn validate_and_apply_notebook_setting(
    vault: &mut Vault,
    index: &VaultIndex,
    key: &str,
    value: &Variant,
) -> Result<bool, String> {
    let Some(setting) = notebook_setting(key) else {
        return Ok(false);
    };
    let normalized = match setting.kind {
        "toggle" => match value {
            Variant::Bool(b) => Variant::Bool(*b),
            _ => return Err(format!("“{key}” is true or false")),
        },
        "choice" => match value {
            Variant::String(s) if setting.options.contains(&s.as_str()) => {
                Variant::String(s.clone())
            }
            _ => {
                return Err(format!("“{key}” is one of {}", setting.options.join(", ")));
            }
        },
        "path" => {
            let Variant::String(raw) = value else {
                return Err(format!(
                    "“{key}” is a path in the notebook, from its root (\"\": the root)"
                ));
            };
            let path = vault_paths::normalize(raw);
            let has_parent = raw.split(['/', '\\']).any(|part| part == "..");
            let has_abs = raw.starts_with('/')
                || raw.starts_with('\\')
                || (raw.len() >= 2 && raw.as_bytes()[1] == b':');
            if raw.contains('\n')
                || raw.contains('\r')
                || utf16_len(raw) > 300
                || has_parent
                || has_abs
                || (!path.is_empty() && vault_paths::is_ignored(&path))
            {
                return Err(format!(
                    "“{key}” is a path in the notebook, from its root (\"\": the root)"
                ));
            }
            if key == "themePage" && !path.is_empty() {
                let valid_theme = index.note(&path).is_some_and(is_theme_page);
                if !valid_theme {
                    return Err(
                        "“themePage” is \"\" or the path of a theme page (a page tagged #theme)"
                            .to_owned(),
                    );
                }
            }
            Variant::String(path)
        }
        _ => {
            let Variant::String(s) = value else {
                return Err(format!(
                    "“{key}” is one line of text (at most 200 characters)"
                ));
            };
            if utf16_len(s) > 200 || s.contains('\n') || s.contains('\r') {
                return Err(format!(
                    "“{key}” is one line of text (at most 200 characters)"
                ));
            }
            Variant::String(s.clone())
        }
    };

    let patch = notebook_setting_change(setting, &normalized);
    let mut next = vault.config().clone();
    for (p_key, p_val) in &patch {
        match p_key.as_str() {
            "journalsFolder" => next.journals_folder = vault_paths::normalize(&p_val.to_qstring()),
            "journalFileFormat" => {
                let raw = p_val.to_qstring();
                let fmt = raw.trim();
                if !is_usable_journal_format(fmt) {
                    return Err(format!(
                        "“journalFileFormat” must name a distinct file for every day (not “{fmt}”)"
                    ));
                }
                next.journal_file_format = fmt.to_owned();
            }
            "newPagesFolder" => {
                next.new_pages_folder = vault_paths::normalize(&p_val.to_qstring());
            }
            "attachmentsFolder" => {
                next.attachments_folder = vault_paths::normalize(&p_val.to_qstring());
            }
            "templatesFolder" => {
                next.templates_folder = vault_paths::normalize(&p_val.to_qstring());
            }
            "journalTemplate" => {
                next.journal_template = vault_paths::normalize(&p_val.to_qstring());
            }
            "weeklyFolder" => next.weekly_folder = vault_paths::normalize(&p_val.to_qstring()),
            "weeklyFileFormat" => {
                let raw = p_val.to_qstring();
                let fmt = raw.trim();
                if !is_valid_periodic_format("weeklyFileFormat", fmt) {
                    return Err(format!(
                        "“weeklyFileFormat” must name a distinct file for every week (not “{fmt}”)"
                    ));
                }
                next.weekly_file_format = fmt.to_owned();
            }
            "weeklyTemplate" => {
                next.weekly_template = vault_paths::normalize(&p_val.to_qstring());
            }
            "monthlyFolder" => next.monthly_folder = vault_paths::normalize(&p_val.to_qstring()),
            "monthlyFileFormat" => {
                let raw = p_val.to_qstring();
                let fmt = raw.trim();
                if !is_valid_periodic_format("monthlyFileFormat", fmt) {
                    return Err(format!(
                        "“monthlyFileFormat” must name a distinct file for every month (not “{fmt}”)"
                    ));
                }
                next.monthly_file_format = fmt.to_owned();
            }
            "monthlyTemplate" => {
                next.monthly_template = vault_paths::normalize(&p_val.to_qstring());
            }
            "defaultReminderTime" => {
                let raw = p_val.to_qstring();
                let trimmed = raw.trim();
                let Some((hh, mm)) = parse_hh_mm(trimmed) else {
                    return Err(format!(
                        "“defaultReminderTime” must be \"HH:mm\" (not “{trimmed}”)"
                    ));
                };
                next.default_reminder_time = Time::new(hh, mm, 0, 0).map_err(|e| e.to_string())?;
            }
            "weekStartsOn" => {
                let day = p_val.to_i64();
                if !(1..=7).contains(&day) {
                    return Err("“weekStartsOn” must be monday … sunday".to_owned());
                }
                next.week_starts_on = day as u8;
            }
            "journalMode" => match p_val.to_qstring().to_lowercase().as_str() {
                "outline" => next.journal_mode = NoteMode::Outline,
                "document" => next.journal_mode = NoteMode::Document,
                other => {
                    return Err(format!(
                        "“journalMode” is outline or document (not “{other}”)"
                    ));
                }
            },
            "pageMode" => match p_val.to_qstring().to_lowercase().as_str() {
                "outline" => next.page_mode = NoteMode::Outline,
                "document" => next.page_mode = NoteMode::Document,
                other => {
                    return Err(format!("“pageMode” is outline or document (not “{other}”)"));
                }
            },
            "flashcards" => {
                let Variant::Map(fc_map) = p_val else {
                    return Err("invalid flashcards setting value".to_owned());
                };
                if !apply_flashcards_config(&mut next.flashcards, fc_map) {
                    return Err("invalid flashcards setting value".to_owned());
                }
            }
            "themePage" => {
                let path = vault_paths::normalize(&p_val.to_qstring());
                if !path.is_empty() && !vault_paths::is_markdown(&path) {
                    return Err(
                        "“themePage” is \"\" or the path of a theme page (a page tagged #theme)"
                            .to_owned(),
                    );
                }
                next.theme_page = path;
            }
            other => return Err(format!("unknown notebook setting “{other}”")),
        }
    }
    if !vault.save_config(&next) {
        let err = vault.error_string().to_owned();
        return Err(if err.is_empty() {
            format!("failed to save notebook setting “{key}”")
        } else {
            err
        });
    }
    Ok(true)
}

#[derive(Clone, Copy)]
enum DeviceSettingSource {
    SettingsPatch(&'static str),
    Layout(&'static str),
    SpellEnabled,
    BuiltinExtension(&'static str),
}

struct SafeDeviceSettingSpec {
    key: &'static str,
    aliases: &'static [&'static str],
    group: &'static str,
    kind: &'static str,
    label: &'static str,
    options: &'static [&'static str],
    min: Option<i64>,
    max: Option<i64>,
    source: DeviceSettingSource,
}

const SAFE_DEVICE_SETTINGS: &[SafeDeviceSettingSpec] = &[
    SafeDeviceSettingSpec {
        key: "theme",
        aliases: &["themeMode", "theme_mode"],
        group: "appearance",
        kind: "choice",
        label: "Theme",
        options: &["system", "light", "dark"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("themeMode"),
    },
    SafeDeviceSettingSpec {
        key: "dark",
        aliases: &[],
        group: "appearance",
        kind: "toggle",
        label: "Dark theme",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("dark"),
    },
    SafeDeviceSettingSpec {
        key: "accent",
        aliases: &[],
        group: "appearance",
        kind: "choice",
        label: "Accent color",
        options: &[
            "coral", "red", "blue", "green", "teal", "violet", "graphite", "custom",
        ],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("accent"),
    },
    SafeDeviceSettingSpec {
        key: "customAccent",
        aliases: &["custom_accent", "accentColor"],
        group: "appearance",
        kind: "color",
        label: "Custom accent color",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("customAccent"),
    },
    SafeDeviceSettingSpec {
        key: "lightSurface",
        aliases: &["light_surface"],
        group: "appearance",
        kind: "choice",
        label: "Light surface",
        options: &["papier2", "paper", "white"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("lightSurface"),
    },
    SafeDeviceSettingSpec {
        key: "darkSurface",
        aliases: &["dark_surface"],
        group: "appearance",
        kind: "choice",
        label: "Dark surface",
        options: &["nocny2", "graphite", "ink", "black", "slate"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("darkSurface"),
    },
    SafeDeviceSettingSpec {
        key: "density",
        aliases: &[],
        group: "appearance",
        kind: "choice",
        label: "Density",
        options: &["compact", "comfortable", "spacious"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("density"),
    },
    SafeDeviceSettingSpec {
        key: "fontScale",
        aliases: &["interfaceScale", "interface_scale"],
        group: "appearance",
        kind: "number",
        label: "Interface scale",
        options: &[],
        min: Some(85),
        max: Some(125),
        source: DeviceSettingSource::SettingsPatch("interfaceScale"),
    },
    SafeDeviceSettingSpec {
        key: "uiFont",
        aliases: &["ui_font", "fontUi"],
        group: "appearance",
        kind: "text",
        label: "UI font",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("uiFont"),
    },
    SafeDeviceSettingSpec {
        key: "readingFont",
        aliases: &["reading_font", "fontEditor"],
        group: "appearance",
        kind: "text",
        label: "Reading font",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("readingFont"),
    },
    SafeDeviceSettingSpec {
        key: "monoFont",
        aliases: &["mono_font", "fontMono"],
        group: "appearance",
        kind: "text",
        label: "Monospace font",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("monoFont"),
    },
    SafeDeviceSettingSpec {
        key: "reducedMotion",
        aliases: &["reduceMotion", "reduce_motion"],
        group: "appearance",
        kind: "toggle",
        label: "Reduce motion",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("reduceMotion"),
    },
    SafeDeviceSettingSpec {
        key: "outlineStyle",
        aliases: &["outline_style"],
        group: "appearance",
        kind: "choice",
        label: "Outline style",
        options: &["dots", "lines"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("outlineStyle"),
    },
    SafeDeviceSettingSpec {
        key: "language",
        aliases: &["ui/language"],
        group: "general",
        kind: "choice",
        label: "Language",
        options: &["en", "pl", "de"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("language"),
    },
    SafeDeviceSettingSpec {
        key: "sidebarHidden",
        aliases: &["sidebar_hidden"],
        group: "layout",
        kind: "toggle",
        label: "Hide sidebar",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::Layout("sidebarHidden"),
    },
    SafeDeviceSettingSpec {
        key: "railExpands",
        aliases: &["rail_expands"],
        group: "layout",
        kind: "toggle",
        label: "Expand navigation rail",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::Layout("railExpands"),
    },
    SafeDeviceSettingSpec {
        key: "defaultNoteMode",
        aliases: &["default_note_mode"],
        group: "editor",
        kind: "choice",
        label: "Default note mode",
        options: &["outline", "document"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("defaultNoteMode"),
    },
    SafeDeviceSettingSpec {
        key: "sourceMode",
        aliases: &["editorSourceMode", "editor_source_mode"],
        group: "editor",
        kind: "toggle",
        label: "Markdown source mode",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("editorSourceMode"),
    },
    SafeDeviceSettingSpec {
        key: "editorFont",
        aliases: &["editor_font", "editorFontFamily"],
        group: "editor",
        kind: "text",
        label: "Editor font",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("editorFont"),
    },
    SafeDeviceSettingSpec {
        key: "editorFontSize",
        aliases: &["editor_font_size"],
        group: "editor",
        kind: "number",
        label: "Editor font size",
        options: &[],
        min: Some(11),
        max: Some(28),
        source: DeviceSettingSource::SettingsPatch("editorFontSize"),
    },
    SafeDeviceSettingSpec {
        key: "lineSpacing",
        aliases: &["editorLineSpacing", "editor_line_spacing"],
        group: "editor",
        kind: "number",
        label: "Line spacing",
        options: &[],
        min: Some(110),
        max: Some(240),
        source: DeviceSettingSource::SettingsPatch("editorLineSpacing"),
    },
    SafeDeviceSettingSpec {
        key: "editorWidth",
        aliases: &["editor_width"],
        group: "editor",
        kind: "choice",
        label: "Editor width",
        options: &["narrow", "normal", "wide", "full"],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("editorWidth"),
    },
    SafeDeviceSettingSpec {
        key: "wordCount",
        aliases: &["wordCountShown", "word_count_shown"],
        group: "editor",
        kind: "toggle",
        label: "Show word count",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("wordCountShown"),
    },
    SafeDeviceSettingSpec {
        key: "typewriter",
        aliases: &["typewriterScrolling", "typewriter_scrolling"],
        group: "editor",
        kind: "toggle",
        label: "Typewriter scrolling",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("typewriterScrolling"),
    },
    SafeDeviceSettingSpec {
        key: "pictureFrames",
        aliases: &["picture_frames"],
        group: "editor",
        kind: "toggle",
        label: "Picture frames",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("pictureFrames"),
    },
    SafeDeviceSettingSpec {
        key: "lightPictureBacking",
        aliases: &["light_picture_backing"],
        group: "editor",
        kind: "toggle",
        label: "Light backing for pictures",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("lightPictureBacking"),
    },
    SafeDeviceSettingSpec {
        key: "codeLineNumbers",
        aliases: &["code_line_numbers"],
        group: "editor",
        kind: "toggle",
        label: "Code line numbers",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("codeLineNumbers"),
    },
    SafeDeviceSettingSpec {
        key: "propertiesExpanded",
        aliases: &["properties_expanded"],
        group: "editor",
        kind: "toggle",
        label: "Expand note properties",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("propertiesExpanded"),
    },
    SafeDeviceSettingSpec {
        key: "taskStatusHistory",
        aliases: &["task_status_history"],
        group: "editor",
        kind: "toggle",
        label: "Task status history",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("taskStatusHistory"),
    },
    SafeDeviceSettingSpec {
        key: "vim",
        aliases: &["vimMode", "vim_mode"],
        group: "editor",
        kind: "toggle",
        label: "Vim mode",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("vimMode"),
    },
    SafeDeviceSettingSpec {
        key: "spellCheck",
        aliases: &["spell_check"],
        group: "editor",
        kind: "toggle",
        label: "Spell check",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SpellEnabled,
    },
    SafeDeviceSettingSpec {
        key: "remindersEnabled",
        aliases: &["reminders_enabled"],
        group: "reminders",
        kind: "toggle",
        label: "Reminders enabled",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("remindersEnabled"),
    },
    SafeDeviceSettingSpec {
        key: "snoozeMinutes",
        aliases: &["snooze_minutes"],
        group: "reminders",
        kind: "number",
        label: "Snooze minutes",
        options: &[],
        min: Some(1),
        max: Some(120),
        source: DeviceSettingSource::SettingsPatch("snoozeMinutes"),
    },
    SafeDeviceSettingSpec {
        key: "alarmRingMinutes",
        aliases: &["alarm_ring_minutes"],
        group: "reminders",
        kind: "number",
        label: "Alarm ring minutes",
        options: &[],
        min: Some(1),
        max: Some(60),
        source: DeviceSettingSource::SettingsPatch("alarmRingMinutes"),
    },
    SafeDeviceSettingSpec {
        key: "notifyMissed",
        aliases: &["notify_missed"],
        group: "reminders",
        kind: "toggle",
        label: "Notify missed reminders",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("notifyMissed"),
    },
    SafeDeviceSettingSpec {
        key: "backgroundCheckMinutes",
        aliases: &["background_check_minutes"],
        group: "reminders",
        kind: "number",
        label: "Background reminder check minutes",
        options: &[],
        min: Some(0),
        max: Some(60),
        source: DeviceSettingSource::SettingsPatch("backgroundCheckMinutes"),
    },
    SafeDeviceSettingSpec {
        key: "extensionNotifications",
        aliases: &["extension_notifications"],
        group: "extensions",
        kind: "toggle",
        label: "Extension notifications",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::SettingsPatch("extensionNotifications"),
    },
    SafeDeviceSettingSpec {
        key: "gym",
        aliases: &["silownia"],
        group: "extensions",
        kind: "toggle",
        label: "Gym extension",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::BuiltinExtension("silownia"),
    },
    SafeDeviceSettingSpec {
        key: "habits",
        aliases: &["nawyki"],
        group: "extensions",
        kind: "toggle",
        label: "Habits extension",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::BuiltinExtension("nawyki"),
    },
    SafeDeviceSettingSpec {
        key: "flashcards",
        aliases: &["fiszki"],
        group: "extensions",
        kind: "toggle",
        label: "Flashcards extension",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::BuiltinExtension("fiszki"),
    },
    SafeDeviceSettingSpec {
        key: "assistant",
        aliases: &["asystent"],
        group: "extensions",
        kind: "toggle",
        label: "Assistant extension",
        options: &[],
        min: None,
        max: None,
        source: DeviceSettingSource::BuiltinExtension("asystent"),
    },
];

fn find_safe_device_setting(raw_key: &str) -> Option<&'static SafeDeviceSettingSpec> {
    let key = raw_key.trim();
    SAFE_DEVICE_SETTINGS
        .iter()
        .find(|s| s.key == key || s.aliases.contains(&key))
}

fn validate_safe_device_setting_value(
    spec: &SafeDeviceSettingSpec,
    value: &Variant,
) -> Result<JsonValue, String> {
    match spec.kind {
        "toggle" => match value {
            Variant::Bool(b) => Ok(JsonValue::Bool(*b)),
            _ => Err(format!("“{}” is true or false", spec.key)),
        },
        "choice" => match value {
            Variant::String(s) if spec.options.contains(&s.as_str()) => {
                Ok(JsonValue::String(s.clone()))
            }
            _ => Err(format!(
                "“{}” is one of {}",
                spec.key,
                spec.options.join(", ")
            )),
        },
        "number" => {
            let num = match value {
                Variant::Int(n) => Some(*n as f64),
                Variant::Double(d) if d.is_finite() => Some(*d),
                _ => None,
            };
            let min = spec.min.unwrap_or(i64::MIN);
            let max = spec.max.unwrap_or(i64::MAX);
            match num {
                Some(d) if d == d.floor() && (d as i64) >= min && (d as i64) <= max => {
                    Ok(JsonValue::from(d as i64))
                }
                _ => Err(format!(
                    "“{}” is a whole number from {min} to {max}",
                    spec.key
                )),
            }
        }
        "color" => match value {
            Variant::String(s) if s.trim().is_empty() => Ok(JsonValue::String(String::new())),
            Variant::String(s) => {
                let norm = normalized_theme_color(s);
                if norm.len() == 7 {
                    Ok(JsonValue::String(norm))
                } else {
                    Err(format!("“{}” is a colour \"#rrggbb\" or \"\"", spec.key))
                }
            }
            _ => Err(format!("“{}” is a colour \"#rrggbb\" or \"\"", spec.key)),
        },
        _ => match value {
            Variant::String(s) if !s.contains('\n') && !s.contains('\r') && utf16_len(s) <= 100 => {
                Ok(JsonValue::String(s.trim().to_owned()))
            }
            _ => Err(format!(
                "“{}” is one line of text (at most 100 characters)",
                spec.key
            )),
        },
    }
}

fn read_safe_device_setting_value(
    spec: &SafeDeviceSettingSpec,
    settings_json: &JsonValue,
    layout_json: &JsonValue,
    spell_json: &JsonValue,
    ext_list_json: &JsonValue,
) -> Variant {
    match spec.source {
        DeviceSettingSource::SettingsPatch(field) => settings_json
            .get(field)
            .map(serde_json_to_variant)
            .unwrap_or(Variant::Null),
        DeviceSettingSource::Layout(field) => layout_json
            .get(field)
            .map(serde_json_to_variant)
            .unwrap_or(Variant::Bool(false)),
        DeviceSettingSource::SpellEnabled => spell_json
            .get("enabled")
            .map(serde_json_to_variant)
            .unwrap_or(Variant::Bool(false)),
        DeviceSettingSource::BuiltinExtension(ext_id) => {
            let enabled = ext_list_json
                .get("extensions")
                .and_then(JsonValue::as_array)
                .and_then(|arr| arr.iter().find(|e| e["id"].as_str() == Some(ext_id)))
                .and_then(|e| e["enabled"].as_bool())
                .unwrap_or(true);
            Variant::Bool(enabled)
        }
    }
}

impl<R: Runtime> AppHostBridge for TauriAppHostBridge<R> {
    fn app_state(&self, locale: &str) -> Result<VariantMap, String> {
        let app = &self.0;
        let (dark, language) = {
            let state = app.state::<Mutex<AppBackend>>();
            let backend = state.lock().unwrap_or_else(|e| e.into_inner());
            let snap = backend.settings_snapshot();
            let lang = match snap.language {
                UiLanguage::Pl => "pl",
                UiLanguage::En => "en",
                UiLanguage::De => "de",
            };
            (snap.dark, lang.to_owned())
        };
        let lang_final = if language.is_empty() {
            locale.to_owned()
        } else {
            language
        };

        let cached_ui = app
            .try_state::<IpcRuntime>()
            .map(|ipc| ipc.snapshot_ui_state())
            .unwrap_or_default();
        let live_window = app.try_state::<IpcRuntime>().and_then(|ipc| {
            ipc.request_ui_blocking(
                app,
                "uiState",
                serde_json::json!({}),
                Duration::from_millis(300),
            )
            .ok()
        });

        let route_val = live_window
            .as_ref()
            .and_then(|w| w.get("currentRoute"))
            .filter(|v| v.is_object());
        let view = route_val
            .and_then(|r| r.get("view"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| (!cached_ui.destination.is_empty()).then(|| cached_ui.destination.clone()))
            .unwrap_or_else(|| "journal".to_owned());

        let path = route_val
            .and_then(|r| r.get("path"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                (view == "page" && !cached_ui.page_id.is_empty()).then(|| cached_ui.page_id.clone())
            });

        let page_title = if view == "page" {
            if !cached_ui.page_title.is_empty()
                && path
                    .as_deref()
                    .is_none_or(|p| p == cached_ui.page_id || cached_ui.page_id.is_empty())
            {
                Some(cached_ui.page_title.clone())
            } else {
                path.as_deref().map(note_display_title)
            }
        } else {
            None
        };

        let date = route_val
            .and_then(|r| r.get("date"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| cached_ui.date.clone().filter(|s| !s.is_empty()));

        let tag = route_val
            .and_then(|r| r.get("tag"))
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| cached_ui.tag.clone().filter(|s| !s.is_empty()));

        let (mut width, mut height) = live_window
            .as_ref()
            .and_then(|w| w.get("window"))
            .map(|win| {
                (
                    win.get("width").and_then(JsonValue::as_i64).unwrap_or(0),
                    win.get("height").and_then(JsonValue::as_i64).unwrap_or(0),
                )
            })
            .unwrap_or((0, 0));
        if width <= 0 || height <= 0 {
            if let (Some(w), Some(h)) = (cached_ui.width, cached_ui.height)
                && w > 0
                && h > 0
            {
                width = w;
                height = h;
            } else if let Some(win) = app.get_webview_window(crate::tray::MAIN_WINDOW)
                && let Ok(size) = win.inner_size()
            {
                let scale = win.scale_factor().unwrap_or(1.0).max(0.5);
                width = (f64::from(size.width) / scale).round() as i64;
                height = (f64::from(size.height) / scale).round() as i64;
            }
        }

        let touch = live_window
            .as_ref()
            .and_then(|w| w.get("touchUi"))
            .and_then(JsonValue::as_bool)
            .or(cached_ui.touch)
            .unwrap_or(cfg!(any(target_os = "android", target_os = "ios")));
        let side_panel = cached_ui.side_panel.unwrap_or(false);
        let narrow = width > 0 && width < 900;

        let mut route = VariantMap::new();
        route.insert("view".into(), vtext(&view));
        if let Some(p) = &path {
            route.insert("path".into(), vtext(p));
        }
        if let Some(title) = &page_title {
            route.insert("page".into(), vtext(title));
        }
        if let Some(d) = &date {
            route.insert("date".into(), vtext(d));
        }
        if let Some(t) = &tag {
            route.insert("tag".into(), vtext(t));
        }
        if view == "extension" {
            if let Some(ext) = cached_ui.extension_id.as_deref().filter(|s| !s.is_empty()) {
                route.insert("extension".into(), vtext(ext));
            }
            if let Some(name) = cached_ui.view_id.as_deref().filter(|s| !s.is_empty()) {
                route.insert("name".into(), vtext(name));
            }
        }

        let mut out = VariantMap::new();
        out.insert("view".into(), vtext(&view));
        out.insert("route".into(), Variant::Map(route));
        if let Some(title) = page_title {
            out.insert("page".into(), vtext(title));
        }
        if let Some(p) = path {
            out.insert("path".into(), vtext(p));
        }
        if let Some(d) = date {
            out.insert("date".into(), vtext(d));
        }
        out.insert("sidePanel".into(), Variant::Bool(side_panel));
        out.insert("platform".into(), vtext(std::env::consts::OS));
        out.insert("touch".into(), Variant::Bool(touch));
        out.insert("narrow".into(), Variant::Bool(narrow));
        out.insert("dark".into(), Variant::Bool(dark));
        out.insert("width".into(), Variant::Int(width));
        out.insert("height".into(), Variant::Int(height));
        out.insert("language".into(), vtext(&lang_final));
        out.insert("version".into(), vtext(env!("CARGO_PKG_VERSION")));
        Ok(out)
    }

    fn app_commands(&self) -> Result<Vec<VariantMap>, String> {
        let raw = collect_palette_commands(&self.0)?;
        let mut out = Vec::with_capacity(raw.len());
        for entry in raw {
            let mut m = VariantMap::new();
            let s = |k: &str| {
                entry
                    .get(k)
                    .and_then(JsonValue::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            m.insert("id".into(), vtext(s("id")));
            m.insert("title".into(), vtext(s("title")));
            m.insert("subtitle".into(), vtext(s("subtitle")));
            m.insert("shortcut".into(), vtext(s("shortcut")));
            m.insert(
                "enabled".into(),
                Variant::Bool(
                    entry
                        .get("enabled")
                        .and_then(JsonValue::as_bool)
                        .unwrap_or(true),
                ),
            );
            out.push(m);
        }
        Ok(out)
    }

    fn app_device_settings(&self) -> Result<Vec<Variant>, String> {
        let settings_json =
            app_dispatch_backend_rpc(&self.0, "settings.get", serde_json::json!({}))?;
        let layout_json = app_dispatch_backend_rpc(&self.0, "layout.get", serde_json::json!({}))
            .unwrap_or_else(|_| serde_json::json!({}));
        let spell_json =
            app_dispatch_backend_rpc(&self.0, "spell.getConfig", serde_json::json!({}))
                .unwrap_or_else(|_| serde_json::json!({}));
        let ext_list_json =
            app_dispatch_backend_rpc(&self.0, "extensions.list", serde_json::json!({}))
                .unwrap_or_else(|_| serde_json::json!({}));

        let mut rows = Vec::with_capacity(SAFE_DEVICE_SETTINGS.len());
        for spec in SAFE_DEVICE_SETTINGS {
            let mut row = VariantMap::new();
            row.insert("key".into(), vtext(spec.key));
            row.insert("scope".into(), vtext("device"));
            row.insert("group".into(), vtext(spec.group));
            row.insert("kind".into(), vtext(spec.kind));
            row.insert("label".into(), vtext(spec.label));
            row.insert(
                "value".into(),
                read_safe_device_setting_value(
                    spec,
                    &settings_json,
                    &layout_json,
                    &spell_json,
                    &ext_list_json,
                ),
            );
            if !spec.options.is_empty() {
                row.insert(
                    "options".into(),
                    Variant::StringList(spec.options.iter().map(|s| (*s).to_owned()).collect()),
                );
            }
            if let Some(min) = spec.min {
                row.insert("min".into(), Variant::Int(min));
            }
            if let Some(max) = spec.max {
                row.insert("max".into(), Variant::Int(max));
            }
            rows.push(Variant::Map(row));
        }
        Ok(rows)
    }

    fn app_get_device_setting(&self, key: &str) -> Result<Option<Variant>, String> {
        let Some(spec) = find_safe_device_setting(key) else {
            return Ok(None);
        };
        let val = match spec.source {
            DeviceSettingSource::SettingsPatch(field) => {
                let settings_json =
                    app_dispatch_backend_rpc(&self.0, "settings.get", serde_json::json!({}))?;
                settings_json
                    .get(field)
                    .map(serde_json_to_variant)
                    .unwrap_or(Variant::Null)
            }
            DeviceSettingSource::Layout(field) => {
                let layout_json =
                    app_dispatch_backend_rpc(&self.0, "layout.get", serde_json::json!({}))?;
                layout_json
                    .get(field)
                    .map(serde_json_to_variant)
                    .unwrap_or(Variant::Bool(false))
            }
            DeviceSettingSource::SpellEnabled => {
                let spell_json =
                    app_dispatch_backend_rpc(&self.0, "spell.getConfig", serde_json::json!({}))?;
                spell_json
                    .get("enabled")
                    .map(serde_json_to_variant)
                    .unwrap_or(Variant::Bool(false))
            }
            DeviceSettingSource::BuiltinExtension(ext_id) => {
                let ext_list_json =
                    app_dispatch_backend_rpc(&self.0, "extensions.list", serde_json::json!({}))?;
                let enabled = ext_list_json
                    .get("extensions")
                    .and_then(JsonValue::as_array)
                    .and_then(|arr| arr.iter().find(|e| e["id"].as_str() == Some(ext_id)))
                    .and_then(|e| e["enabled"].as_bool())
                    .unwrap_or(true);
                Variant::Bool(enabled)
            }
        };
        Ok(Some(val))
    }

    fn app_set_device_setting(
        &self,
        key: &str,
        value: &Variant,
    ) -> Result<DeviceSettingOutcome, String> {
        let Some(spec) = find_safe_device_setting(key) else {
            return Ok(DeviceSettingOutcome::NotFound);
        };
        let validated = validate_safe_device_setting_value(spec, value)?;
        match spec.source {
            DeviceSettingSource::SettingsPatch(field) => {
                let mut patch = serde_json::Map::new();
                patch.insert(field.to_owned(), validated);
                let _ = app_dispatch_backend_rpc(
                    &self.0,
                    "settings.set",
                    serde_json::json!({ "patch": patch }),
                )?;
                Ok(DeviceSettingOutcome::Applied)
            }
            DeviceSettingSource::Layout(field) => {
                let mut patch = serde_json::Map::new();
                patch.insert(field.to_owned(), validated);
                let _ = app_dispatch_backend_rpc(&self.0, "layout.set", JsonValue::Object(patch))?;
                Ok(DeviceSettingOutcome::Applied)
            }
            DeviceSettingSource::SpellEnabled => {
                let _ = app_dispatch_backend_rpc(
                    &self.0,
                    "spell.setConfig",
                    serde_json::json!({ "enabled": validated }),
                )?;
                Ok(DeviceSettingOutcome::Applied)
            }
            DeviceSettingSource::BuiltinExtension(ext_id) => {
                let enabled = validated.as_bool().unwrap_or(true);
                Ok(DeviceSettingOutcome::Deferred(
                    PendingAppAction::ToggleBuiltin {
                        id: ext_id.to_owned(),
                        enabled,
                    },
                ))
            }
        }
    }

    fn apply_app_actions(&self, actions: Vec<PendingAppAction>) -> Result<(), String> {
        apply_pending_app_actions(&self.0, actions)
    }

    fn is_locked(&self) -> bool {
        self.0
            .try_state::<Mutex<AppBackend>>()
            .is_some_and(|s| s.lock().unwrap_or_else(|e| e.into_inner()).is_locked())
    }

    fn extension_notifications_enabled(&self) -> bool {
        self.0.try_state::<Mutex<AppBackend>>().is_none_or(|s| {
            s.lock()
                .unwrap_or_else(|e| e.into_inner())
                .settings_snapshot()
                .extension_notifications
        })
    }

    fn can_deliver_notifications(&self) -> bool {
        if cfg!(target_os = "android") {
            return true;
        }
        self.0
            .get_webview_window(crate::tray::MAIN_WINDOW)
            .is_some()
            || self
                .0
                .try_state::<crate::reminders::ReminderRuntime>()
                .is_some()
    }

    fn deliver_extension_notification(
        &self,
        delivery: &ExtNotificationEventDto,
    ) -> Result<bool, String> {
        if self.is_locked() {
            return Err("locked".to_owned());
        }
        if !self.extension_notifications_enabled() {
            return Err("turned off".to_owned());
        }
        let os_title = if delivery.title.trim().is_empty() {
            delivery.extension_title.clone()
        } else {
            format!("{} — {}", delivery.extension_title, delivery.title)
        };
        #[cfg(not(target_os = "android"))]
        let delivered_os = self
            .0
            .try_state::<crate::reminders::ReminderRuntime>()
            .is_some_and(|rt| {
                rt.show_extension_notification(
                    delivery.id.clone(),
                    os_title.clone(),
                    delivery.text.clone(),
                    delivery.page_path.clone(),
                )
            });
        #[cfg(target_os = "android")]
        let delivered_os = {
            let payload = tauri_plugin_brulion_android::AndroidExtensionNotification {
                id: native_id_for(&delivery.id),
                title: os_title.clone(),
                body: delivery.text.clone(),
                path: delivery.page_path.clone().unwrap_or_default(),
            };
            tauri::async_runtime::block_on(
                tauri_plugin_brulion_android::show_extension_notification(&self.0, payload),
            )
            .unwrap_or(false)
        };
        let has_window = self
            .0
            .get_webview_window(crate::tray::MAIN_WINDOW)
            .is_some();
        if !delivered_os && !has_window {
            return Err("not available here".to_owned());
        }
        if let Some(state) = self.0.try_state::<Mutex<AppBackend>>() {
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.record_runtime_notification(
                delivery.id.clone(),
                NotificationKind::System,
                os_title,
                delivery.text.clone(),
                delivery.page_path.clone(),
            );
        }
        let mut event_payload = delivery.clone();
        event_payload.delivered_os = delivered_os;
        if let Err(e) = self.0.emit(EXTENSION_NOTIFY_EVENT, &event_payload) {
            log::warn!("cannot emit {EXTENSION_NOTIFY_EVENT}: {e}");
            if !delivered_os {
                return Err("not available here".to_owned());
            }
        }
        Ok(delivered_os)
    }

    fn emit_timers_update(&self, event: &ExtTimersEventDto) {
        if let Err(e) = self.0.emit(EXTENSION_TIMERS_EVENT, event) {
            log::warn!("cannot emit {EXTENSION_TIMERS_EVENT}: {e}");
        }
    }

    fn arm_platform_timer(&self, req: &TimerArmRequest) -> bool {
        #[cfg(not(target_os = "android"))]
        {
            let _ = req;
            false
        }
        #[cfg(target_os = "android")]
        {
            let alarm = tauri_plugin_brulion_android::AndroidTimerAlarm {
                id: req.native_id,
                key: req.notification_id.clone(),
                title: req.title.clone(),
                body: req.body.clone(),
                at: req.end_ms,
                vault: req.vault_id.clone(),
                path: String::new(),
            };
            matches!(
                tauri::async_runtime::block_on(tauri_plugin_brulion_android::schedule_timer(
                    &self.0, alarm
                )),
                Ok(res) if res.scheduled == 1 && res.exact
            )
        }
    }

    fn cancel_platform_timer(&self, notification_id: &str) {
        #[cfg(not(target_os = "android"))]
        {
            let _ = notification_id;
        }
        #[cfg(target_os = "android")]
        {
            let _ = tauri::async_runtime::block_on(tauri_plugin_brulion_android::cancel_timer(
                &self.0,
                native_id_for(notification_id),
            ));
        }
    }

    fn deliver_timer_ended(&self, ended: &EndedExtensionTimer) {
        if ended.late {
            if !ended.native_armed {
                self.cancel_platform_timer(&ended.notification_id);
            }
            return;
        }
        if !ended.native_armed {
            self.cancel_platform_timer(&ended.notification_id);
            #[cfg(not(target_os = "android"))]
            if !self.is_locked()
                && self.extension_notifications_enabled()
                && let Some(rt) = self.0.try_state::<crate::reminders::ReminderRuntime>()
            {
                let _ = rt.show_extension_notification(
                    ended.notification_id.clone(),
                    ended.heading.clone(),
                    ended.body.clone(),
                    None,
                );
            }
        }
        if let Some(state) = self.0.try_state::<Mutex<AppBackend>>() {
            let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
            backend.record_runtime_notification(
                ended.notification_id.clone(),
                NotificationKind::Reminder,
                ended.heading.clone(),
                ended.body.clone(),
                None,
            );
        }
        let toast = ShellEvent::Toast {
            id: ended.id.clone(),
            message: ended.toast_message.clone(),
            tone: Some(ToastTone::Neutral),
            action_label: None,
            action_command_id: None,
        };
        if let Err(e) = self.0.emit(SHELL_EVENT, toast) {
            log::warn!("cannot emit timer end toast: {e}");
        }
    }
}

/// Executes queued `brulion.app` UI/deferred actions in order after a Luau/WASM call returns.
pub(crate) fn apply_pending_app_actions<R: Runtime>(
    app: &AppHandle<R>,
    actions: Vec<PendingAppAction>,
) -> Result<(), String> {
    for action in actions {
        match action {
            PendingAppAction::Navigate { parsed, raw_params } => {
                app_dispatch_navigate(app, *parsed, &raw_params)?;
            }
            PendingAppAction::Open { page, line, side } => {
                app_dispatch_open(app, &page, line, side)?;
            }
            PendingAppAction::Back => {
                app_dispatch_back(app)?;
            }
            PendingAppAction::Run { raw_id } => {
                app_dispatch_run_command(app, &raw_id)?;
            }
            PendingAppAction::Toast {
                extension,
                text,
                tone,
                button,
            } => {
                let btn_ref = button.as_ref().map(|(l, c)| (l.as_str(), c.as_str()));
                app_dispatch_toast(app, &extension, &text, tone.as_deref(), btn_ref)?;
            }
            PendingAppAction::ToggleBuiltin { id, enabled } => {
                let _ = app_dispatch_backend_rpc(
                    app,
                    "extensions.toggle",
                    serde_json::json!({ "id": id, "enabled": enabled }),
                )?;
            }
        }
    }
    Ok(())
}

fn validate_app_navigate(args: &VariantMap) -> Result<(ParsedNavigate, JsonValue), String> {
    let route_variant = args
        .get("route")
        .ok_or_else(|| "navigate requires a view name or route table".to_owned())?;
    let route_json = variant_to_serde_json(route_variant);
    let params_json = serde_json::json!({ "route": route_json });
    let parsed = parse_navigate_params(&params_json).map_err(|(_, msg)| msg)?;
    match parsed.destination {
        "page" if parsed.page_id.as_deref().unwrap_or("").is_empty() => {
            return Err("navigate to \"page\" requires `page` or `path`".to_owned());
        }
        "extension" if parsed.extension_id.as_deref().unwrap_or("").is_empty() => {
            return Err("navigate to \"extension\" requires `extension`".to_owned());
        }
        "pdf" if parsed.file_path.as_deref().unwrap_or("").is_empty() => {
            return Err("navigate to \"pdf\" requires `filePath`".to_owned());
        }
        _ => {}
    }
    Ok((parsed, params_json))
}

// ---------------------------------------------------------------------------
// Per-call capture buffer wired to `NotebookHost` callbacks
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Clone)]
struct CallCapture {
    logs: Vec<String>,
    mutated_paths: Vec<String>,
    notices: Vec<String>,
    #[cfg(test)]
    notifications: Vec<ExtNotificationEventDto>,
    last_timer: Option<ExtTimerDto>,
    open_page: Option<String>,
    app_actions: Vec<PendingAppAction>,
}

impl CallCapture {
    fn reset_call(&mut self) {
        self.logs.clear();
        self.mutated_paths.clear();
        self.notices.clear();
        #[cfg(test)]
        self.notifications.clear();
        self.last_timer = None;
        self.open_page = None;
        self.app_actions.clear();
    }

    /// Adds what a later part of the same call did.
    fn absorb(&mut self, later: &CallCapture) {
        let room = MAX_CAPTURE_LOGS.saturating_sub(self.logs.len());
        self.logs.extend(later.logs.iter().take(room).cloned());
        for path in &later.mutated_paths {
            self.push_mutated(path);
        }
        self.notices.extend(later.notices.iter().cloned());
        #[cfg(test)]
        self.notifications
            .extend(later.notifications.iter().cloned());
        if later.last_timer.is_some() {
            self.last_timer.clone_from(&later.last_timer);
        }
        if later.open_page.is_some() {
            self.open_page.clone_from(&later.open_page);
        }
        self.app_actions.extend(later.app_actions.iter().cloned());
    }

    fn push_log(&mut self, ext: &str, message: &str) {
        if self.logs.len() >= MAX_CAPTURE_LOGS {
            return;
        }
        if ext.is_empty() || ext == CONSOLE_EXT_ID {
            self.logs.push(message.to_owned());
        } else {
            self.logs.push(format!("[{ext}] {message}"));
        }
    }

    fn push_mutated(&mut self, path: &str) {
        if !path.is_empty() && !self.mutated_paths.iter().any(|p| p == path) {
            self.mutated_paths.push(path.to_owned());
        }
    }
}

// ---------------------------------------------------------------------------
// A call into an extension on its way through questions and `brulion.ai`
// ---------------------------------------------------------------------------

/// What the caller of an extension gets once its call has ended.
#[derive(Debug, Clone)]
enum CallOrigin {
    /// An action of the view: the view drawn anew, with the action's message.
    Action { view_id: String },
    /// A command, or an answered question: its value and message.
    Command,
    /// A reaction (`brulion.on`): nobody waits for it. Its value goes to the console.
    Reaction {
        hook: Hook,
        depth: i64,
        /// [`Turn::outside`], until a page it made was counted ([`VmSession::count_answer`]).
        outside: bool,
    },
}

/// The answers a caller gave along with its arguments (`choice`, `answer`, `form`), each for the
/// first question of its kind.
#[derive(Debug, Clone, Default)]
struct GivenAnswers {
    args: VariantMap,
    choice_used: bool,
    ask_used: bool,
    form_used: bool,
}

/// A call into the extension `extension` that has not ended yet.
#[derive(Debug, Clone)]
struct OpenCall {
    extension: String,
    origin: CallOrigin,
    is_wasm: bool,
    started: Instant,
    answers: GivenAnswers,
    /// What it did before it last waited for the model.
    done: CallCapture,
    ai_rounds: u32,
}

impl OpenCall {
    /// How deep in a chain of extensions answering each other its writes are.
    fn depth_of_writes(&self) -> i64 {
        match self.origin {
            CallOrigin::Reaction { depth, .. } => depth + 1,
            CallOrigin::Action { .. } | CallOrigin::Command => 1,
        }
    }
}

/// A call of the session that waits for the model.
struct AiCall {
    /// Its number in the engine.
    engine_call: i64,
    call: OpenCall,
    /// Dropped with the call: whoever asks the model for it then stops (`AiTicket::call_gone`).
    _alive: oneshot::Sender<()>,
}

/// A call that has ended.
#[derive(Debug)]
enum CallDone {
    Action(Box<ExtActionResultDto>),
    Command(Box<ExtCommandResultDto>),
    Reaction(ReactionDone),
}

/// What a reaction did, for the app to show.
#[derive(Debug, Default)]
struct ReactionDone {
    mutated_paths: Vec<String>,
    notices: Vec<String>,
    #[cfg(test)]
    notifications: Vec<ExtNotificationEventDto>,
}

/// What a round of reactions did.
#[derive(Debug, Default)]
pub(crate) struct ReactionRound {
    pub mutated_paths: Vec<String>,
    pub notices: Vec<String>,
    #[cfg(test)]
    pub notifications: Vec<ExtNotificationEventDto>,
    #[cfg(test)]
    pub ended_timers: Vec<ExtTimerEndedDto>,
    /// The reactions that wait for the model ([`answer_reaction`]).
    pub waiting: Vec<WaitingReaction>,
}

/// A reaction that stopped at `brulion.ai`.
#[derive(Debug)]
pub(crate) struct WaitingReaction(CallStep);

impl ReactionRound {
    fn add(&mut self, step: CallStep) {
        match step {
            CallStep::Done(CallDone::Reaction(done)) => {
                for path in done.mutated_paths {
                    if !self.mutated_paths.contains(&path) {
                        self.mutated_paths.push(path);
                    }
                }
                self.notices.extend(done.notices);
                #[cfg(test)]
                self.notifications.extend(done.notifications);
            }
            CallStep::Done(CallDone::Action(_) | CallDone::Command(_)) => {}
            waiting @ CallStep::Model { .. } => self.waiting.push(WaitingReaction(waiting)),
        }
    }
}

/// How far a call came: to its end, or to a `brulion.ai` that has to be answered first.
#[derive(Debug)]
enum CallStep {
    Done(CallDone),
    Model {
        ticket: Box<AiTicket>,
        origin: CallOrigin,
    },
}

/// What a call ends with when it may not wait for the model any longer.
const AI_CALL_ENDED: &str = "The request to the AI model ended: the app was locked, the \
                             extension was switched off or changed, or another notebook was \
                             opened.";

/// The same of a reaction, which Restricted Mode ends too.
const AI_REACTION_ENDED: &str = "The request to the AI model ended: the app was locked, \
                                 Restricted mode was switched on, the extension was switched \
                                 off or changed, or another notebook was opened.";

/// The result of a call whose extension is gone while it waited for the model.
fn call_given_up(origin: &CallOrigin, extension: &str) -> CallDone {
    match origin {
        CallOrigin::Action { view_id } => CallDone::Action(Box::new(ExtActionResultDto {
            ok: false,
            view: ExtViewResultDto {
                extension_id: extension.to_owned(),
                view_id: view_id.clone(),
                title: extension.to_owned(),
                root: ExtNodeDto::Alert {
                    title: String::new(),
                    text: AI_CALL_ENDED.to_owned(),
                    tone: "warning".to_owned(),
                },
                logs: Vec::new(),
                elapsed_ms: 0,
                timer: None,
                error: Some(AI_CALL_ENDED.to_owned()),
            },
            toast: None,
            toast_tone: None,
            mutated_paths: Vec::new(),
            open_page: None,
            question: None,
            error: Some(AI_CALL_ENDED.to_owned()),
            app_actions: Vec::new(),
        })),
        CallOrigin::Command => CallDone::Command(Box::new(ExtCommandResultDto::failed(
            Instant::now(),
            AI_CALL_ENDED.to_owned(),
        ))),
        CallOrigin::Reaction { .. } => CallDone::Reaction(ReactionDone::default()),
    }
}

impl ExtCommandResultDto {
    fn failed(started: Instant, error: String) -> Self {
        Self {
            ok: false,
            output: String::new(),
            value: JsonValue::Null,
            logs: Vec::new(),
            toast: None,
            toast_tone: None,
            open_page: None,
            mutated_paths: Vec::new(),
            elapsed_ms: elapsed_ms_since(started),
            question: None,
            error: Some(error),
            app_actions: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Vault-scoped sandboxed Luau VM Session (runs on worker thread or unit tests)
// ---------------------------------------------------------------------------

/// Whether an extension's code may run on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunState {
    /// Switched on and — for code that comes from the notebook — approved: loaded in the VM.
    Running,
    /// Switched off on this device: nothing of it is loaded.
    Off,
    /// Switched on, but this version of its code has no approval on this device.
    Approval,
    /// Switched on and approved, yet it cannot run (its errors say why).
    Blocked,
    /// Switched on and approved, but failed while loading in the VM.
    Error,
}

impl RunState {
    const fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Off => "off",
            Self::Approval => "approval",
            Self::Blocked => "blocked",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone)]
struct LoadedExtensionMeta {
    /// The id `extensions.list` gives it: a built-in's own ("silownia"), `wasm:<path>`,
    /// `page:<path>` or `file:<path>`.
    id: String,
    name: String,
    description: String,
    builtin: bool,
    permissions: Vec<String>,
    path: Option<String>,
    errors: Vec<String>,
    /// The id a macro (`{{ext:licznik-slow/…}}`) names it by: the title's slug, "" for none.
    alias: String,
    state: RunState,
    /// A page that replaces a built-in runs under the built-in's id.
    runs_as: Option<String>,
    /// Its code was loaded for this run (`app load`): the id it was loaded by and who sent it.
    live: Option<(String, String)>,
}

impl LoadedExtensionMeta {
    /// Whether `name` is its id or its other name: live code of that name takes its place.
    fn is_named(&self, name: &str) -> bool {
        self.id == name || (!self.alias.is_empty() && self.alias == name)
    }
}

/// What tells one version of live code from another: its source and what it may do.
fn live_key(source: &str, permissions: &[String]) -> String {
    let mut permissions: Vec<&str> = permissions.iter().map(String::as_str).collect();
    permissions.sort_unstable();
    format!(
        "live:{}:{}",
        source_fingerprint(source),
        permissions.join(",")
    )
}

/// Code ready to be loaded into one of the two engines.
enum ExtCode {
    Luau(Box<Extension>),
    /// Verified WASM binary (embedded or companion bytes already checked against device approval).
    Wasm(Box<WasmPlugin>),
    /// A built-in as shipped: its compiled WASM plugin when this build has one, else its Luau.
    Builtin(Box<Extension>),
}

/// One extension found in the notebook or built in, with what may be loaded of it.
struct Candidate {
    meta: LoadedExtensionMeta,
    /// `None`: nothing of it runs (switched off, not approved, nothing runnable).
    code: Option<ExtCode>,
    /// What the loaded code is known by: the same key means the same code, kept as it is.
    key: String,
}

/// An extension loaded in one of the engines.
#[derive(Debug, Clone)]
struct LoadedRecord {
    key: String,
    permissions: Vec<String>,
    error: Option<String>,
}

/// Everything outside the indexed notes that decides which code is loaded: when neither this
/// nor the notes nor the switches change, the loaded extensions stay as they are.
#[derive(Debug, Default, PartialEq, Eq)]
struct LoadInputs {
    /// `.brulion/ext-approvals.json`, as it is on disk.
    approvals: Vec<u8>,
    /// The built-ins' edited sources (`.brulion/extensions/<id>.luau`), by built-in id.
    overrides: Vec<(String, String)>,
    /// Path, size and modification time of the notebook's `.luau` and `.wasm` files.
    code_files: Vec<(String, i64, i64)>,
}

/// Bounded monotonic ring buffer of Luau console & extension output lines (`app console`).
#[derive(Debug, Default)]
struct ConsoleLogBuffer {
    last_n: u64,
    lines: VecDeque<ExtConsoleLineDto>,
}

impl ConsoleLogBuffer {
    fn push(&mut self, kind: &str, text: &str, source: &str) -> u64 {
        self.last_n = self.last_n.saturating_add(1);
        let n = self.last_n;
        if self.lines.len() >= MAX_CONSOLE_RING {
            self.lines.pop_front();
        }
        self.lines.push_back(ExtConsoleLineDto {
            n,
            kind: kind.to_owned(),
            text: text.to_owned(),
            source: source.to_owned(),
        });
        n
    }

    fn query(&self, since: Option<u64>, limit: usize) -> ExtConsoleHistoryDto {
        let cap = limit.clamp(1, 1000);
        let first = self.lines.front().map_or(0, |l| l.n);
        let last = self.last_n;
        let lines: Vec<ExtConsoleLineDto> = match since {
            Some(s) => self
                .lines
                .iter()
                .filter(|l| l.n > s)
                .take(cap)
                .cloned()
                .collect(),
            None => {
                let skip = self.lines.len().saturating_sub(cap);
                self.lines.iter().skip(skip).cloned().collect()
            }
        };
        let next = lines.last().map_or(last, |l| l.n);
        ExtConsoleHistoryDto {
            lines,
            next,
            first,
            last,
        }
    }
}

/// Live-loaded IPC Luau extension active for the current run (`app load`).
#[derive(Debug, Clone)]
struct LiveOverride {
    id: String,
    title: String,
    source: String,
    permissions: Vec<String>,
    who: String,
}

impl LiveOverride {
    fn to_info(&self) -> LiveExtensionInfoDto {
        LiveExtensionInfoDto {
            id: self.id.clone(),
            title: self.title.clone(),
            who: self.who.clone(),
            permissions: self.permissions.clone(),
            state: "running".to_owned(),
            error: None,
        }
    }

    fn to_snapshot(&self) -> LiveExtensionSnapshot {
        LiveExtensionSnapshot {
            id: self.id.clone(),
            title: self.title.clone(),
            source: self.source.clone(),
            permissions: self.permissions.clone(),
            who: self.who.clone(),
        }
    }
}

/// What the VM's sessions and the app read of each other without a request to the worker.
#[derive(Clone, Default)]
struct SharedVmState {
    console_log: Arc<Mutex<ConsoleLogBuffer>>,
    live_registry: Arc<Mutex<LiveRegistryState>>,
    /// What `brulion.aiModel()` answers: the model of Settings → AI, as the last request found it.
    ai_model: Arc<Mutex<VariantMap>>,
    /// Told after every request what the extensions react to.
    feed: Arc<ReactionFeed>,
    /// What the extensions of the notebooks that were open wrote and showed in the last hour, by the
    /// notebook's folder: opening it again begins no new hour.
    spent: Arc<Mutex<HashMap<String, (ReactionWrites, ExtensionNotifyLimiter)>>>,
    /// Live Tauri app host bridge serving `brulion.app` state, commands, device settings, and UI
    /// actions (attached lazily on the first request with an `AppHandle`).
    host_bridge: Arc<Mutex<Option<Arc<dyn AppHostBridge>>>>,
}

/// Shared snapshot of active live IPC extensions and their UI contributions.
#[derive(Debug, Default)]
struct LiveRegistryState {
    extensions: BTreeMap<String, LiveExtensionInfoDto>,
    contributions: Vec<ExtensionContributionDto>,
    /// The ids they run under ([`VmSession::live_run_id`]).
    running_ids: Vec<String>,
}

/// The notebook a request runs in: its folder and the device state folder `AppShell` keeps for
/// it (`<app data>/vaults/<vault id>`, or the notebook's own `.brulion/state` without one — see
/// `brulion_app_shell::AppShell::device_state_dir`). The VM opens the notebook on that same
/// folder, so it reads and writes the one `store.json` the shell and `brulion-cli` use: the
/// extensions' settings (`extensions/settings/<id>`) among its keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmNotebook {
    /// The notebook's folder (absolute).
    pub root: String,
    /// The notebook's device state folder, as `AppShell` resolved it (absolute).
    pub device_state: String,
}

impl VmNotebook {
    /// The notebook open in `backend` with its device state folder; `None` without one.
    pub fn of_backend(backend: &AppBackend) -> Option<Self> {
        let root = backend.active_vault_path()?;
        // `AppShell` has a device state folder for every notebook it opened: without one the
        // notebook is not open there, and the VM must not run on a store of its own instead.
        let device_state = backend
            .device_state_dir()
            .filter(|dir| !dir.trim().is_empty())?;
        Some(Self {
            root: normalize_root_str(root),
            device_state: device_state.to_owned(),
        })
    }

    /// The notebook at `root` with its device state in its own `.brulion/state`, where
    /// `AppShell` keeps it without a data folder of its own (tests that do not look at it).
    #[cfg(test)]
    fn in_notebook_state(root: &str) -> Self {
        let root = normalize_root_str(root);
        let device_state = format!("{}/.brulion/state", root.trim_end_matches('/'));
        Self { root, device_state }
    }
}

/// What the reactions of one extension wrote since `since`.
#[derive(Debug)]
struct Written {
    since: Instant,
    writes: usize,
    grown: usize,
    /// Requests to the model.
    asked: usize,
}

/// How much reactions may write: nobody watches them, and what they are told of comes from a sync
/// too. A command or an action, which the user starts, has no such limit.
#[derive(Debug, Default)]
struct ReactionWrites {
    /// Whether a reaction runs now.
    counting: bool,
    /// Whether that one made a page.
    made: bool,
    of: HashMap<String, Written>,
    /// Who came to the end of what it may since the session looked last.
    over: Vec<(String, Stopped)>,
}

impl ReactionWrites {
    /// `extension` writes a page that grows by `grown` bytes.
    fn write(&mut self, extension: &str, grown: usize, now: Instant) -> Result<(), String> {
        if !self.counting {
            return Ok(());
        }
        let so_far = self.so_far(extension, now);
        let after = so_far.grown.saturating_add(grown);
        if so_far.writes >= MAX_REACTION_WRITES || after > MAX_REACTION_GROWTH {
            self.over.push((extension.to_owned(), Stopped::Writes));
            return Err(format!(
                "too much: the reactions of an extension make at most {MAX_REACTION_WRITES} \
                 writes and add at most {} MB in an hour",
                MAX_REACTION_GROWTH / 1_000_000
            ));
        }
        so_far.writes += 1;
        so_far.grown = after;
        Ok(())
    }

    /// A reaction of `extension` asks the model.
    fn ask(&mut self, extension: &str, now: Instant) -> Result<(), String> {
        let so_far = self.so_far(extension, now);
        if so_far.asked >= MAX_REACTION_ASKS {
            self.over.push((extension.to_owned(), Stopped::Asks));
            return Err(format!(
                "too much: the reactions of an extension ask the model at most \
                 {MAX_REACTION_ASKS} times in an hour"
            ));
        }
        so_far.asked += 1;
        Ok(())
    }

    fn so_far(&mut self, extension: &str, now: Instant) -> &mut Written {
        let fresh = || Written {
            since: now,
            writes: 0,
            grown: 0,
            asked: 0,
        };
        let so_far = self.of.entry(extension.to_owned()).or_insert_with(fresh);
        if now.saturating_duration_since(so_far.since) >= REACTION_WRITES_TIME {
            *so_far = fresh();
        }
        so_far
    }
}

/// What a call that waits for an answer knew of the notebook.
struct Parked {
    extension: String,
    /// The notes as they were.
    texts: HashMap<SharedPath, Arc<str>>,
    /// … and where the names of the notes led.
    names: Arc<NameTable>,
    /// What it read, and has to read again already.
    seen: SeenPages,
}

/// The timers extensions started, each with its extension (`None`: stopped).
type TimerCalls = Rc<RefCell<Vec<(String, Option<TimerSpec>)>>>;

struct VmSession {
    vault_root: String,
    /// The notebook's device state folder ([`VmNotebook::device_state`]).
    device_state: String,
    locale: String,
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    engine: Engine,
    wasm_engine: WasmEngine,
    capture: Rc<RefCell<CallCapture>>,
    console_log: Arc<Mutex<ConsoleLogBuffer>>,
    live_overrides: BTreeMap<String, LiveOverride>,
    live_registry: Arc<Mutex<LiveRegistryState>>,
    meta: Vec<LoadedExtensionMeta>,
    last_view_params: ViewParamsCache,
    /// Last successful rendered view per `(ext_id, view_id)` so a suspended WASM call can keep
    /// displaying its view without re-entering a parked `wasmi` store.
    last_rendered_views: HashMap<(String, String), ExtViewResultDto>,
    /// The extension each live suspended call `(call_id, is_wasm)` belongs to, and how often the
    /// command asked the model before it.
    suspended_meta: HashMap<(i64, bool), (String, u32)>,
    /// The calls that wait for the model, by the id of their [`AiTicket`].
    ai_calls: BTreeMap<u64, AiCall>,
    /// The switches of `extensions.list` (id → on), as the last request gave them.
    enabled_map: EnabledMap,
    /// What is loaded and running in the engines, by id (failed loads are never inserted here).
    loaded: HashMap<String, LoadedRecord>,
    /// Extensions whose latest code failed to load, tracked separately so they are not retried on
    /// every refresh while still excluded from `loaded` / `"running"`.
    failed: HashMap<String, LoadedRecord>,
    /// The inputs the loaded set was made from (`None`: nothing loaded yet).
    inputs: Option<LoadInputs>,
    /// The app gave its switches: what the user switched on is loaded.
    switches_known: bool,
    /// Which reactions are to run, and of what.
    reactions: Reactions,
    /// What happened to the notes while extensions ran that [`Self::reactions`] has yet to hear
    /// of.
    steps: Rc<RefCell<Vec<Step>>>,
    reaction_writes: Rc<RefCell<ReactionWrites>>,
    shown: Rc<RefCell<ExtensionNotifyLimiter>>,
    ext_titles: Rc<RefCell<HashMap<String, String>>>,
    /// The extensions whose reactions were stopped ([`Stopped`]), and why; kept in the device state.
    stopped: BTreeMap<String, String>,
    /// The monotonic clock those answers are counted by (tests set another).
    now: Box<dyn Fn() -> Instant>,
    /// The wall clock in epoch ms used by persistent timers and `brulion.notify` rate limiting
    /// (tests swap in a fake clock).
    wall_now_ms: Rc<RefCell<Box<dyn Fn() -> i64>>>,
    /// What the user has yet to hear of that.
    untold: Vec<String>,
    /// The calls that wait for an answer, by their number and engine.
    parked: RefCell<HashMap<(i64, bool), Parked>>,
    /// [`NotebookHost::seen`].
    seen: Rc<RefCell<SeenPages>>,
    /// Of the calls since the last [`Self::settle`].
    timer_calls: TimerCalls,
    timers: ExtensionTimerManager,
    /// Whether reactions may run ([`ReactionFeed::may_run`]).
    feed: Arc<ReactionFeed>,
    /// Live app host bridge (when running inside the Tauri app).
    host_bridge: Arc<Mutex<Option<Arc<dyn AppHostBridge>>>>,
}

// ---------------------------------------------------------------------------
// Which code may run: the switches and the approvals of this device
// ---------------------------------------------------------------------------

/// The approvals of this device, kept in the notebook's own folder by `brulion-app-shell`
/// (`extensions.approveVersion`): `{ "approvals": { "<path or id>": { "hash": … } } }`.
const EXT_APPROVALS_REL: &str = ".brulion/ext-approvals.json";

/// Where `extensions.saveSource` keeps a built-in's edited source: `<id>.luau` in it.
const EXT_OVERRIDE_DIR_REL: &str = ".brulion/extensions";

/// The most an approvals file or an edited source may take (as `brulion-app-shell` reads them).
const MAX_POLICY_FILE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Default, Deserialize)]
struct ApprovalsFile {
    /// By path or id; an entry that is not understood approves nothing, the others stay.
    #[serde(default)]
    approvals: BTreeMap<String, JsonValue>,
}

/// The digest an approval is kept by: `brulion-app-shell`'s `source_fingerprint` (two 64-bit
/// FNV-1a passes over the file's text, as 32 hex digits). The two must stay the same function.
fn source_fingerprint(source: &str) -> String {
    brulion_app_shell::source_fingerprint(source)
}

fn is_text_and_companion_approved(
    approvals: &BTreeMap<String, String>,
    id: &str,
    path: &str,
    text: &str,
    companion_wasm: Option<&[u8]>,
) -> bool {
    let digest = brulion_app_shell::approval_fingerprint_bytes(text, companion_wasm);
    [path, id]
        .into_iter()
        .any(|key| approvals.get(key).is_some_and(|hash| *hash == digest))
}

fn read_policy_file(vault_root: &str, rel: &str) -> Option<Vec<u8>> {
    let full = Path::new(vault_root).join(rel);
    let meta = fs::metadata(&full).ok()?;
    if !meta.is_file() || meta.len() > MAX_POLICY_FILE_BYTES {
        return None;
    }
    fs::read(&full).ok()
}

/// The approved digests by path or id; a missing or broken file approves nothing.
fn parse_approvals(raw: &[u8]) -> BTreeMap<String, String> {
    serde_json::from_slice::<ApprovalsFile>(raw)
        .map(|file| {
            file.approvals
                .into_iter()
                .filter_map(|(key, entry)| {
                    let hash = entry.get("hash")?.as_str()?;
                    // `brulion-app-shell` lists one without it as not approved.
                    entry.get("source")?.as_str()?;
                    (!hash.is_empty()).then(|| (key, hash.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `text` — the whole file at `path`, as `brulion-app-shell` reads it — is the version
/// approved on this device.
fn is_text_approved(
    approvals: &BTreeMap<String, String>,
    id: &str,
    path: &str,
    text: &str,
) -> bool {
    let digest = source_fingerprint(text);
    [path, id]
        .into_iter()
        .any(|key| approvals.get(key).is_some_and(|hash| *hash == digest))
}

fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// A built-in is on unless it was switched off.
fn builtin_enabled(enabled_map: &EnabledMap, id: &str) -> bool {
    brulion_app_shell::ext_registry::is_extension_enabled_for_vault(enabled_map, None, id, None)
}

/// Code from the notebook is off unless it was switched on for this notebook: by its
/// vault-scoped id (`<vault_root>::<id>`), bare id, or path under another kind's prefix.
fn vault_code_enabled(enabled_map: &EnabledMap, vault_root: &str, id: &str, path: &str) -> bool {
    let candidates = [
        id.to_owned(),
        format!("page:{path}"),
        format!("wasm:{path}"),
        format!("file:{path}"),
        path.to_owned(),
    ];
    for key in &candidates {
        let scoped = format!("{vault_root}::{key}");
        if let Some(on) = enabled_map.get(&scoped) {
            return *on;
        }
    }
    for key in &candidates {
        if let Some(on) = enabled_map.get(key) {
            return *on;
        }
    }
    false
}

/// The names `brulion-app-shell` also takes for the built-ins.
fn canonical_ext_id(raw: &str) -> &str {
    brulion_app_shell::ext_registry::canonical_extension_id(raw)
}

/// `brulion.require`'s gate: a module page runs only in the version approved on this device.
/// Checks the exact `content` already loaded by `NotebookHost::module` (never stale in-memory
/// `index` text and never re-reading disk a second time / TOCTOU), accepting both `<path>` and
/// `page:<path>` approval keys (including approvals recorded with a leading UTF-8 BOM stripped
/// when `Vault::read_text` decoded the page).
fn module_gate(vault_root: String) -> ModuleAllowedFn {
    Rc::new(move |path: &str, _code_hash: &str, content: &str| {
        let approvals = read_policy_file(&vault_root, EXT_APPROVALS_REL)
            .map(|raw| parse_approvals(&raw))
            .unwrap_or_default();
        let page_key = format!("page:{path}");
        let approved = is_text_approved(&approvals, &page_key, path, content)
            || (!content.starts_with('\u{feff}')
                && is_text_approved(&approvals, &page_key, path, &format!("\u{feff}{content}")));
        if approved {
            String::new()
        } else {
            "waits for approval on this device".to_owned()
        }
    })
}

/// Outcome of checking a WASM plugin note (and any companion `.wasm` binary) against switches
/// and device approval.
enum WasmCodeApproval {
    Off,
    Approval,
    Blocked(String),
    Running { companion_bytes: Option<Vec<u8>> },
}

/// Why an extension may not be called.
struct Denied {
    /// "off" | "approval" | "blocked" | "unknown" | "error".
    state: &'static str,
    message: String,
}

fn is_property_extension_page(note: &brulion_index::ParsedNote) -> bool {
    if is_extension_page(note) {
        return true;
    }
    for map in [&note.properties, &note.frontmatter] {
        for (k, v) in map {
            if k.eq_ignore_ascii_case("extension") || k.eq_ignore_ascii_case("rozszerzenie") {
                let text = v.to_qstring();
                let trimmed = text.trim();
                if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("false") && trimmed != "0" {
                    return true;
                }
            }
        }
    }
    false
}

fn parse_luau_file_permissions(source: &str) -> Vec<String> {
    let mut perms = Vec::new();
    for line in source.lines().take(20) {
        let trimmed = line.trim();
        let Some(comment) = trimmed.strip_prefix("--") else {
            continue;
        };
        let body = comment.trim();
        let rest = body
            .strip_prefix("permissions:")
            .or_else(|| body.strip_prefix("uprawnienia:"));
        if let Some(words) = rest {
            for word in words.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
                let folded = fold_key(word);
                let mapped = match folded.as_str() {
                    "write" | "zapis" | "pisanie" => Some("write"),
                    "ai" | "si" => Some("ai"),
                    "app" | "aplikacja" => Some("app"),
                    _ => None,
                };
                if let Some(p) = mapped
                    && !perms.iter().any(|existing| existing == p)
                {
                    perms.push(p.to_owned());
                }
            }
        }
    }
    perms.sort();
    perms
}

fn parse_luau_file_description(source: &str) -> String {
    for line in source.lines().take(12) {
        let trimmed = line.trim();
        let Some(comment) = trimmed.strip_prefix("--") else {
            continue;
        };
        let body = comment.trim();
        if let Some(desc) = body
            .strip_prefix("description:")
            .or_else(|| body.strip_prefix("opis:"))
        {
            let clean = desc.trim();
            if !clean.is_empty() {
                return clean.to_owned();
            }
        }
    }
    String::new()
}

/// Brings the index up to the files on disk; `true` when a note was added, changed or removed.
fn index_vault_files(vault: &mut Vault, index: &mut VaultIndex) -> bool {
    let all_files = vault.files();
    let mut active_paths: HashSet<String> = HashSet::with_capacity(all_files.len());
    let mut changed = false;
    index.begin_batch(Links::AtEnd);
    for stat in &all_files {
        if stat.is_dir
            || vault_paths::is_ignored(&stat.path)
            || vault_paths::is_conflict_copy(&stat.path)
        {
            continue;
        }
        active_paths.insert(stat.path.clone());
        if reads_text(&stat.path) {
            let text = vault.read_text(&stat.path).unwrap_or_default();
            let unchanged = index
                .content(&stat.path)
                .is_some_and(|existing| existing.as_ref() == text.as_str());
            if !unchanged {
                index.update(&stat.path, &text);
                changed = true;
            }
        } else if !index.contains(&stat.path) {
            index.update(&stat.path, "");
            changed = true;
        }
    }
    let existing_paths: Vec<String> = index
        .paths()
        .iter()
        .map(|p| p.as_ref().to_owned())
        .collect();
    for path in existing_paths {
        if !active_paths.contains(&path) {
            index.remove(&path);
            changed = true;
        }
    }
    index.end_batch(Links::AtEnd);
    changed
}

impl VmSession {
    /// A session with every switch at its default: the built-ins on, the notebook's own
    /// extensions off.
    #[cfg(test)]
    fn open(vault_root: &str, locale: &str) -> Result<Self, String> {
        Self::open_with(vault_root, locale, EnabledMap::new())
    }

    #[cfg(test)]
    fn open_with(vault_root: &str, locale: &str, enabled_map: EnabledMap) -> Result<Self, String> {
        Self::open_notebook_with(
            &VmNotebook::in_notebook_state(vault_root),
            locale,
            enabled_map,
        )
    }

    #[cfg(test)]
    fn open_notebook_with(
        notebook: &VmNotebook,
        locale: &str,
        enabled_map: EnabledMap,
    ) -> Result<Self, String> {
        Self::open_with_shared(
            notebook,
            locale,
            enabled_map,
            SharedVmState::default(),
            BTreeMap::new(),
        )
    }

    fn open_with_shared(
        notebook: &VmNotebook,
        locale: &str,
        enabled_map: EnabledMap,
        shared: SharedVmState,
        live_overrides: BTreeMap<String, LiveOverride>,
    ) -> Result<Self, String> {
        let SharedVmState {
            console_log,
            live_registry,
            ai_model,
            feed,
            spent,
            host_bridge,
        } = shared;
        let root_path = validate_root(&notebook.root)?;
        let root_norm = normalize_root_str(&root_path.to_string_lossy());
        let device_state = notebook.device_state.trim();
        if device_state.is_empty() || !Path::new(device_state).is_absolute() {
            return Err(format!(
                "Cannot open vault for Luau VM: no device state folder for {root_norm}"
            ));
        }
        let lang = normalize_locale(Some(locale));

        let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
        let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
        // The device state `AppShell` uses for this notebook: one `store.json` (the extensions'
        // settings among its keys) and one version history for the shell, the VM and
        // `brulion-cli`.
        let mut vault_raw = Vault::new(&root_norm, device_state, fs, clock);
        // Whatever an extension stores (`brulion.setSetting`) is saved at once — merged with
        // the keys others saved in the meantime — so the shell and the next run read it.
        vault_raw.store().set_flush_delay(0);
        vault_raw.leave_outside_changes_to_another();
        vault_raw
            .open()
            .map_err(|e| format!("Cannot open vault for Luau VM: {e}"))?;

        let mut index_raw = VaultIndex::new(dialect_config(vault_raw.config()));
        index_raw.set_time_zone(jiff::tz::TimeZone::system());
        index_vault_files(&mut vault_raw, &mut index_raw);
        let _ = vault_raw.take_events();

        let vault = Rc::new(RefCell::new(vault_raw));
        let index = Rc::new(RefCell::new(index_raw));
        let capture = Rc::new(RefCell::new(CallCapture::default()));
        let steps = Rc::new(RefCell::new(Vec::new()));
        let (written, shown_before) = spent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&root_norm)
            .unwrap_or_default();
        let reaction_writes = Rc::new(RefCell::new(written));
        let shown = Rc::new(RefCell::new(shown_before));
        let stopped = vault.borrow().store_ref().get(STOPPED_KEY);
        let stopped = stopped.as_object().into_iter().flat_map(|kept| kept.iter());
        let stopped = stopped
            .map(|(id, why)| (id.as_str().to_string(), why.to_qstring()))
            .collect();
        let timer_calls = TimerCalls::default();
        let wall_now_ms: Rc<RefCell<Box<dyn Fn() -> i64>>> =
            Rc::new(RefCell::new(Box::new(|| {
                jiff::Timestamp::now().as_millisecond()
            })));
        let ext_titles = Rc::new(RefCell::new(HashMap::from([(
            CONSOLE_EXT_ID.to_owned(),
            "Luau console".to_owned(),
        )])));
        let timers = ExtensionTimerManager::from_store(
            &vault.borrow().store_ref().get(TIMERS_KEY),
            (wall_now_ms.borrow())(),
        );

        let mut host_raw = NotebookHost::new(
            Rc::clone(&vault),
            Rc::clone(&index),
            HostOptions {
                language: lang.clone(),
                ui_language: lang.clone(),
                update_index: true,
                max_blocks: 20_000,
                dry_run: false,
                module_allowed: Some(module_gate(root_norm.clone())),
                ..HostOptions::default()
            },
        );
        {
            let cap = Rc::clone(&capture);
            let ring = Arc::clone(&console_log);
            host_raw.on_log = Some(Box::new(move |ext, msg| {
                cap.borrow_mut().push_log(ext, msg);
                let src = if ext.is_empty() || ext == CONSOLE_EXT_ID {
                    "console"
                } else {
                    ext
                };
                ring.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("print", msg, src);
            }));
        }
        {
            let cap = Rc::clone(&capture);
            let steps = Rc::clone(&steps);
            host_raw.on_written = Some(Box::new(move |ext, path| {
                cap.borrow_mut().push_mutated(path);
                steps.borrow_mut().push(Step::Written {
                    extension: ext.to_owned(),
                    path: path.to_owned(),
                });
            }));
        }
        {
            let writes = Rc::clone(&reaction_writes);
            host_raw.on_may_write = Some(Box::new(move |ext, grown| {
                writes.borrow_mut().write(ext, grown, Instant::now())
            }));
            let writes = Rc::clone(&reaction_writes);
            host_raw.on_made = Some(Box::new(move |_, _| writes.borrow_mut().made = true));
        }
        {
            let steps = Rc::clone(&steps);
            host_raw.on_outside_change = Some(Box::new(move |path, held, there| {
                steps.borrow_mut().push(Step::Outside {
                    path: path.to_owned(),
                    held,
                    there,
                });
            }));
        }
        {
            let cap = Rc::clone(&capture);
            let calls = Rc::clone(&timer_calls);
            host_raw.on_extension_timer = Some(Box::new(move |ext, spec| {
                calls
                    .borrow_mut()
                    .push((ext.to_owned(), (spec.seconds > 0).then(|| spec.clone())));
                let mut guard = cap.borrow_mut();
                if spec.seconds > 0 {
                    guard.last_timer = Some(ExtTimerDto {
                        extension_id: ext.to_owned(),
                        seconds: spec.seconds,
                        label: spec.label.clone(),
                        message: spec.message.clone(),
                    });
                } else {
                    guard.last_timer = None;
                }
            }));
        }
        {
            let cap = Rc::clone(&capture);
            let calls = Rc::clone(&timer_calls);
            host_raw.on_timer = Some(Box::new(move |ext, seconds, label| {
                calls.borrow_mut().push((
                    ext.to_owned(),
                    (seconds > 0).then(|| TimerSpec {
                        seconds,
                        label: label.to_owned(),
                        message: String::new(),
                    }),
                ));
                let mut guard = cap.borrow_mut();
                if seconds > 0 {
                    guard.last_timer = Some(ExtTimerDto {
                        extension_id: ext.to_owned(),
                        seconds,
                        label: label.to_owned(),
                        message: String::new(),
                    });
                } else {
                    guard.last_timer = None;
                }
            }));
        }
        {
            #[cfg(test)]
            let cap = Rc::clone(&capture);
            let shown = Rc::clone(&shown);
            let ext_titles_for_notify = Rc::clone(&ext_titles);
            let index_for_notify = Rc::clone(&index);
            let bridge_for_notify = Arc::clone(&host_bridge);
            let feed_for_notify = Arc::clone(&feed);
            let live_for_notify = Arc::clone(&live_registry);
            let wall_now_for_notify = Rc::clone(&wall_now_ms);
            let lang_for_notify = lang.clone();
            host_raw.on_notify = Some(Box::new(move |ext, spec| {
                if spec.text.trim().is_empty() {
                    return Err("empty".to_owned());
                }
                let is_live = live_for_notify
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .running_ids
                    .iter()
                    .any(|running| running == ext);
                if feed_for_notify.is_restricted()
                    && !is_builtin_id(ext)
                    && ext != CONSOLE_EXT_ID
                    && !is_live
                {
                    return Err("restricted mode".to_owned());
                }
                let Some(host) = bridge_for_notify
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
                else {
                    return Err("not available here".to_owned());
                };
                if host.is_locked() {
                    return Err("locked".to_owned());
                }
                if !host.extension_notifications_enabled() {
                    return Err("turned off".to_owned());
                }
                if !host.can_deliver_notifications() {
                    return Err("not available here".to_owned());
                }
                // Validate/resolve `page` before checking quota so a missing or traversal target
                // never burns one of the extension's 10 hourly slots.
                let page_raw = spec.page.trim();
                let (page, page_path) = if page_raw.is_empty() {
                    (None, None)
                } else {
                    let resolved = resolve_notify_page_path(&index_for_notify.borrow(), page_raw)?;
                    (Some(page_raw.to_owned()), Some(resolved))
                };
                let now_ms = (wall_now_for_notify.borrow())();
                shown.borrow_mut().check_available(ext, now_ms)?;
                let ext_title = {
                    let titles = ext_titles_for_notify.borrow();
                    titles
                        .get(ext)
                        .filter(|s| !s.trim().is_empty())
                        .cloned()
                        .unwrap_or_else(|| {
                            let builtin = builtin_name(ext, &lang_for_notify);
                            if !builtin.trim().is_empty() {
                                builtin
                            } else {
                                ext.to_owned()
                            }
                        })
                };
                let delivery = ExtNotificationEventDto {
                    id: format!("ext-notify-{}", NOTIFY_SEQ.fetch_add(1, Ordering::Relaxed)),
                    extension_id: ext.to_owned(),
                    extension_title: one_line_label(&ext_title, ext),
                    title: spec.title.clone(),
                    text: spec.text.clone(),
                    page,
                    page_path,
                    timestamp_ms: now_ms,
                    delivered_os: false,
                };
                let _delivered_os = host.deliver_extension_notification(&delivery)?;
                shown.borrow_mut().record(ext, now_ms);
                #[cfg(test)]
                cap.borrow_mut()
                    .notifications
                    .push(ExtNotificationEventDto {
                        delivered_os: _delivered_os,
                        ..delivery
                    });
                Ok(())
            }));
        }
        host_raw.on_ai_model = Some(Box::new(move || {
            ai_model.lock().unwrap_or_else(|e| e.into_inner()).clone()
        }));
        {
            let cap = Rc::clone(&capture);
            let vault_for_app = Rc::clone(&vault);
            let index_for_app = Rc::clone(&index);
            let shown = Rc::clone(&shown);
            let writes = Rc::clone(&reaction_writes);
            let wall_now_for_app = Rc::clone(&wall_now_ms);
            let lang_for_app = lang.clone();
            let bridge_for_app = Arc::clone(&host_bridge);
            host_raw.on_app = Some(Box::new(move |ext, operation, args| {
                let bridge = bridge_for_app
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let read_vault_cfg =
                    || -> VariantMap { vault_config_variant_map(vault_for_app.borrow().config()) };
                match operation {
                    "state" => {
                        if let Some(host) = bridge {
                            return host.app_state(&lang_for_app).map(Variant::Map);
                        }
                        let mut state = VariantMap::new();
                        state.insert("view".into(), vtext(""));
                        state.insert("route".into(), Variant::Map(VariantMap::new()));
                        state.insert("platform".into(), vtext(std::env::consts::OS));
                        state.insert(
                            "touch".into(),
                            Variant::Bool(cfg!(any(target_os = "android", target_os = "ios"))),
                        );
                        state.insert("narrow".into(), Variant::Bool(false));
                        state.insert("dark".into(), Variant::Bool(false));
                        state.insert("width".into(), Variant::Int(0));
                        state.insert("height".into(), Variant::Int(0));
                        state.insert("sidePanel".into(), Variant::Bool(false));
                        state.insert("language".into(), vtext(&lang_for_app));
                        state.insert("version".into(), vtext(env!("CARGO_PKG_VERSION")));
                        Ok(Variant::Map(state))
                    }
                    "commands" => {
                        let Some(host) = bridge else {
                            return Err(
                                "brulion.app.commands requires a running app window".to_owned()
                            );
                        };
                        let list = host.app_commands()?.into_iter().map(Variant::Map).collect();
                        Ok(Variant::List(list))
                    }
                    "settings" => {
                        let mut rows = if let Some(host) = bridge {
                            host.app_device_settings()?
                        } else {
                            Vec::new()
                        };
                        let cfg = read_vault_cfg();
                        rows.extend(notebook_setting_rows(&cfg));
                        Ok(Variant::List(rows))
                    }
                    "get" => {
                        let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                        if is_restricted_app_setting(&key) {
                            return Err(format!(
                                "setting “{key}” is restricted and cannot be accessed by extensions"
                            ));
                        }
                        if let Some(host) = bridge.as_ref()
                            && let Some(val) = host.app_get_device_setting(&key)?
                        {
                            return Ok(val);
                        }
                        let cfg = read_vault_cfg();
                        match notebook_setting(&key) {
                            Some(setting) => Ok(notebook_setting_value(setting, &cfg)),
                            None => {
                                if bridge.is_none() && find_safe_device_setting(&key).is_some() {
                                    return Err(format!(
                                        "setting “{key}” requires a running app window"
                                    ));
                                }
                                let candidates = SAFE_DEVICE_SETTINGS
                                    .iter()
                                    .map(|s| s.key)
                                    .chain(notebook_settings().iter().map(|s| s.key));
                                match nearest_name(&key, candidates) {
                                    Some(near) => Err(format!(
                                        "unknown setting “{key}” (did you mean “{near}”?)"
                                    )),
                                    None => Err(format!("unknown setting “{key}”")),
                                }
                            }
                        }
                    }
                    "set" => {
                        let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                        if is_restricted_app_setting(&key) {
                            return Err(format!(
                                "setting “{key}” is restricted and cannot be changed by extensions"
                            ));
                        }
                        let value = args.get("value").cloned().unwrap_or(Variant::Null);
                        if validate_and_apply_notebook_setting(
                            &mut vault_for_app.borrow_mut(),
                            &index_for_app.borrow(),
                            &key,
                            &value,
                        )? {
                            let md_cfg = dialect_config(vault_for_app.borrow().config());
                            index_for_app.borrow_mut().set_config(md_cfg);
                            cap.borrow_mut().push_mutated(VAULT_CONFIG_PATH);
                            return Ok(Variant::Null);
                        }
                        let Some(host) = bridge else {
                            return Err(format!(
                                "brulion.app.set(“{key}”) requires a running app window"
                            ));
                        };
                        match host.app_set_device_setting(&key, &value)? {
                            DeviceSettingOutcome::Applied => Ok(Variant::Null),
                            DeviceSettingOutcome::Deferred(action) => {
                                cap.borrow_mut().app_actions.push(action);
                                Ok(Variant::Null)
                            }
                            DeviceSettingOutcome::NotFound => {
                                let candidates = SAFE_DEVICE_SETTINGS
                                    .iter()
                                    .map(|s| s.key)
                                    .chain(notebook_settings().iter().map(|s| s.key));
                                match nearest_name(&key, candidates) {
                                    Some(near) => Err(format!(
                                        "unknown setting “{key}” (did you mean “{near}”?)"
                                    )),
                                    None => Err(format!("unknown setting “{key}”")),
                                }
                            }
                        }
                    }
                    "navigate" => {
                        if bridge.is_none() {
                            return Err(
                                "brulion.app.navigate requires a running app window".to_owned()
                            );
                        }
                        let (parsed, raw_params) = validate_app_navigate(args)?;
                        cap.borrow_mut()
                            .app_actions
                            .push(PendingAppAction::Navigate {
                                parsed: Box::new(parsed),
                                raw_params,
                            });
                        Ok(Variant::Null)
                    }
                    "open" => {
                        if bridge.is_none() {
                            return Err("brulion.app.open requires a running app window".to_owned());
                        }
                        let target = args
                            .get("page")
                            .or_else(|| args.get("path"))
                            .or_else(|| args.get("target"))
                            .map(Variant::to_qstring)
                            .unwrap_or_default();
                        let trimmed = target.trim();
                        if trimmed.is_empty() {
                            return Err("the page's name is empty".to_owned());
                        }
                        let line = args.get("line").and_then(|v| match v {
                            Variant::Int(n) if *n >= 1 => Some(*n),
                            Variant::Double(d) if d.is_finite() && *d >= 1.0 => Some(*d as i64),
                            _ => None,
                        });
                        let side = args.get("side").is_some_and(Variant::to_bool);
                        cap.borrow_mut().app_actions.push(PendingAppAction::Open {
                            page: trimmed.to_owned(),
                            line,
                            side,
                        });
                        Ok(Variant::Null)
                    }
                    "back" => {
                        if bridge.is_none() {
                            return Err("brulion.app.back requires a running app window".to_owned());
                        }
                        cap.borrow_mut().app_actions.push(PendingAppAction::Back);
                        Ok(Variant::Null)
                    }
                    "run" => {
                        let Some(host) = bridge else {
                            return Err("brulion.app.run requires a running app window".to_owned());
                        };
                        let raw_id = args
                            .get("id")
                            .map(Variant::to_qstring)
                            .unwrap_or_default()
                            .trim()
                            .to_owned();
                        if raw_id.is_empty() {
                            return Err("command id is empty".to_owned());
                        }
                        if parse_ipc_image_command(&raw_id, None).is_some() {
                            return Err(format!(
                                "command “{raw_id}” cannot be run from an extension"
                            ));
                        }
                        let cmds = host.app_commands()?;
                        let known_ids: Vec<String> = cmds
                            .iter()
                            .filter_map(|m| m.get("id").map(Variant::to_qstring))
                            .filter(|s| !s.is_empty())
                            .collect();
                        let canonical = resolve_command_id(&raw_id);
                        let found = known_ids.iter().any(|id| id == &raw_id || id == canonical);
                        if !found {
                            let near = nearest_name(&raw_id, known_ids.iter().map(String::as_str))
                                .or_else(|| {
                                    nearest_name(canonical, known_ids.iter().map(String::as_str))
                                });
                            return match near {
                                Some(suggestion) => Err(format!(
                                    "unknown command “{raw_id}” (did you mean “{suggestion}”?)"
                                )),
                                None => Err(format!("unknown command “{raw_id}”")),
                            };
                        }
                        cap.borrow_mut()
                            .app_actions
                            .push(PendingAppAction::Run { raw_id });
                        Ok(Variant::Null)
                    }
                    "toast" => {
                        let in_reaction = writes.borrow().counting;
                        if !in_reaction && bridge.is_none() {
                            return Err(
                                "brulion.app.toast requires a running app window".to_owned()
                            );
                        }
                        let msg = args
                            .get("text")
                            .or_else(|| args.get("message"))
                            .map(Variant::to_qstring)
                            .unwrap_or_default();
                        let trimmed = msg.trim();
                        if trimmed.is_empty() {
                            return Err("the text is empty".to_owned());
                        }
                        let tone = args
                            .get("tone")
                            .map(Variant::to_qstring)
                            .filter(|s| !s.trim().is_empty());
                        let button = args.get("button").and_then(|v| {
                            let m = v.to_map();
                            let label = m.get("label")?.to_qstring();
                            let cmd = m.get("command")?.to_qstring();
                            (!label.trim().is_empty() && !cmd.trim().is_empty())
                                .then_some((label, cmd))
                        });
                        if in_reaction {
                            if let Err(why) = shown
                                .borrow_mut()
                                .one_more(ext, (wall_now_for_app.borrow())())
                            {
                                log::debug!("extension {ext}: a message is not shown: {why}");
                                return Ok(Variant::Null);
                            }
                            if tone.is_none() && button.is_none() {
                                // Plain reaction toasts flow through `round.notices` so the
                                // extension title is prefixed and delivered once the round settles.
                                cap.borrow_mut().notices.push(trimmed.to_owned());
                                return Ok(Variant::Null);
                            }
                            if bridge.is_none() {
                                return Err(
                                    "brulion.app.toast requires a running app window".to_owned()
                                );
                            }
                        }
                        cap.borrow_mut().app_actions.push(PendingAppAction::Toast {
                            extension: ext.to_owned(),
                            text: trimmed.to_owned(),
                            tone,
                            button,
                        });
                        Ok(Variant::Null)
                    }
                    other => Err(format!("unsupported brulion.app operation “{other}”")),
                }
            }));
        }

        let seen = Rc::clone(&host_raw.seen);
        let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(host_raw));
        let engine = Engine::new();
        engine.start(Rc::clone(&host), DEFAULT_VM_LIMITS)?;
        let wasm_engine = WasmEngine::new();
        wasm_engine.start(host, WasmLimits::default())?;

        let mut session = Self {
            vault_root: root_norm,
            device_state: device_state.to_owned(),
            locale: lang,
            vault,
            index,
            engine,
            wasm_engine,
            capture,
            console_log,
            live_overrides,
            live_registry,
            meta: Vec::new(),
            last_view_params: HashMap::new(),
            last_rendered_views: HashMap::new(),
            suspended_meta: HashMap::new(),
            ai_calls: BTreeMap::new(),
            enabled_map,
            loaded: HashMap::new(),
            failed: HashMap::new(),
            inputs: None,
            switches_known: false,
            reactions: Reactions::default(),
            steps,
            reaction_writes,
            shown,
            ext_titles,
            stopped,
            now: Box::new(Instant::now),
            wall_now_ms,
            untold: Vec::new(),
            parked: RefCell::default(),
            seen,
            timer_calls,
            timers,
            feed,
            host_bridge: Arc::clone(&host_bridge),
        };
        // Hidden sandboxed environment for the Interactive Luau Console.
        let console_ext = Extension::new(CONSOLE_EXT_ID, "")
            .permissions(["write", "app"])
            .named("console");
        let _ = session.engine.load(&console_ext);
        session.refresh_extensions(true);
        session.sync_live_registry();
        session.settle(1);
        let now_ms = (session.wall_now_ms.borrow())();
        let vault_id = session.vault.borrow().id().to_owned();
        let locale = session.locale.clone();
        let rearm_requests = session
            .timers
            .arm_requests(now_ms, &vault_id, &locale, |id| {
                session.extension_display_title(id)
            });
        if !rearm_requests.is_empty() {
            if let Some(host) = session.current_host_bridge() {
                let before = session.timers.to_store();
                for req in &rearm_requests {
                    let armed = host.arm_platform_timer(req);
                    session.timers.set_native_armed(
                        &req.extension_id,
                        &req.timer_id,
                        req.end_ms,
                        armed,
                    );
                }
                if session.timers.to_store() != before {
                    session.keep_timers();
                }
            }
            session.emit_timers_state(Vec::new());
        }
        Ok(session)
    }

    /// Reads the notebook's files again; `true` when a note was added, changed or removed.
    fn sync_from_disk(&mut self) -> bool {
        let mut vault = self.vault.borrow_mut();
        if vault.open().is_ok() {
            let mut index = self.index.borrow_mut();
            let changed = index_vault_files(&mut vault, &mut index);
            let _ = vault.take_events();
            changed
        } else {
            false
        }
    }

    /// Reads the notebook's `store.json` again: what the shell (the settings dialog) or
    /// `brulion-cli` saved since the last request is what the extensions read now. This
    /// session's own changes not saved yet stay on top.
    fn reload_device_state(&mut self) {
        let mut vault = self.vault.borrow_mut();
        let store = vault.store();
        if !store.reload() {
            log::warn!(
                "Luau VM: cannot read the device state again: {}",
                store.error_string()
            );
        }
        for warning in store.take_warnings() {
            log::warn!("Luau VM: {warning}");
        }
    }

    /// Saves what this session changed in `store.json` (an extension's `brulion.setSetting`),
    /// merged with the keys others saved since: the shell and the next request read it. A save
    /// that fails is logged and tried again after the next request.
    fn persist_device_state(&mut self) {
        let mut vault = self.vault.borrow_mut();
        let store = vault.store();
        store.flush();
        for failure in store.take_save_failures() {
            log::warn!("Luau VM: {failure}");
        }
        for warning in store.take_warnings() {
            log::warn!("Luau VM: {warning}");
        }
    }

    /// Follows the files on disk, then loads and unloads what changed with them.
    #[cfg(test)]
    fn sync_and_refresh(&mut self) {
        self.follow(None);
    }

    /// Takes the switches of this request; an extension switched off is unloaded right away.
    #[cfg(test)]
    fn set_enabled_map(&mut self, enabled_map: &EnabledMap) {
        self.follow(Some(enabled_map));
    }

    /// Brings the session up to this request: the files on disk and, when the request has
    /// them, the switches — then loads and unloads, once, what changed with either.
    fn follow(&mut self, enabled_map: Option<&EnabledMap>) {
        self.reload_device_state();
        let changed = self.sync_from_disk();
        self.follow_loaded(enabled_map, changed);
    }

    /// The part of [`Self::follow`] after the files: what they and the switches change of the
    /// extensions that run.
    fn follow_loaded(&mut self, enabled_map: Option<&EnabledMap>, mut changed: bool) {
        self.settle(1);
        if let Some(map) = enabled_map
            && self.enabled_map != *map
        {
            self.enabled_map = map.clone();
            changed = true;
        }
        self.refresh_extensions(changed);
        // (An extension may write while it loads.)
        self.settle(1);
    }

    /// What decides the loaded set besides the notes and the switches, as it is on disk now.
    fn read_load_inputs(&self) -> LoadInputs {
        let approvals = read_policy_file(&self.vault_root, EXT_APPROVALS_REL).unwrap_or_default();
        let mut overrides = Vec::new();
        for builtin in builtin_extensions() {
            let id = builtin.extension.id;
            let rel = format!("{EXT_OVERRIDE_DIR_REL}/{id}.luau");
            if let Some(source) = read_policy_file(&self.vault_root, &rel)
                .and_then(|bytes| String::from_utf8(bytes).ok())
            {
                overrides.push((id, source));
            }
        }
        let mut code_files: Vec<(String, i64, i64)> = self
            .vault
            .borrow()
            .files()
            .into_iter()
            .filter(|f| {
                let lower = f.path.to_ascii_lowercase();
                !f.is_dir
                    && !vault_paths::is_ignored(&f.path)
                    && !vault_paths::is_conflict_copy(&f.path)
                    && (lower.ends_with(".luau") || lower.ends_with(".wasm"))
            })
            .map(|f| (f.path, f.size, f.mtime))
            .collect();
        code_files.sort();
        LoadInputs {
            approvals,
            overrides,
            code_files,
        }
    }

    /// Loads what may run now and unloads what may not: after the notes changed
    /// (`notes_changed`), or the approvals, a built-in's edited source or a code file did.
    /// Nothing is touched when none of them changed, and an extension whose code and state
    /// stayed the same keeps running as it is.
    fn refresh_extensions(&mut self, notes_changed: bool) {
        let inputs = self.read_load_inputs();
        if !notes_changed && self.inputs.as_ref() == Some(&inputs) {
            return;
        }
        let candidates = self.discover(&inputs);
        self.apply_candidates(candidates);
        self.inputs = Some(inputs);
    }

    /// The whole file at `path` when it is the version approved on this device.
    fn approved_text(
        &self,
        approvals: &BTreeMap<String, String>,
        id: &str,
        path: &str,
    ) -> Option<String> {
        let bytes = self.vault.borrow_mut().read_binary(path)?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        is_text_approved(approvals, id, path, &text).then_some(text)
    }

    /// Whether the code of a WASM plugin note (including any companion `.wasm` binary) may run.
    ///
    /// For companion-file plugins, returns the exact byte buffer whose digest matched the device
    /// approval so `load_code` never re-reads the companion `.wasm` file from disk (TOCTOU).
    fn wasm_note_code_state(
        &self,
        approvals: &BTreeMap<String, String>,
        id: &str,
        path: &str,
        indexed: &str,
        companion: Option<&str>,
    ) -> WasmCodeApproval {
        if !vault_code_enabled(&self.enabled_map, &self.vault_root, id, path) {
            return WasmCodeApproval::Off;
        }
        let Some(bytes) = self.vault.borrow_mut().read_binary(path) else {
            return WasmCodeApproval::Approval;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if indexed != text && indexed != strip_bom(&text) {
            return WasmCodeApproval::Approval;
        }
        let companion_bytes = match companion {
            Some(rel) => match self.vault.borrow_mut().read_binary(rel) {
                Some(b) => {
                    if b.len() > MAX_WASM_BYTES {
                        return WasmCodeApproval::Blocked(format!(
                            "WASM binary exceeds maximum size ({MAX_WASM_BYTES} bytes)"
                        ));
                    }
                    Some(b)
                }
                None => return WasmCodeApproval::Approval,
            },
            None => None,
        };
        if is_text_and_companion_approved(approvals, id, path, &text, companion_bytes.as_deref()) {
            WasmCodeApproval::Running { companion_bytes }
        } else {
            WasmCodeApproval::Approval
        }
    }

    /// Whether the code of the note at `path` may run: it is switched on, and the text the
    /// index holds — the one that would run — is the approved version.
    fn note_code_state(
        &self,
        approvals: &BTreeMap<String, String>,
        id: &str,
        path: &str,
        indexed: &str,
    ) -> RunState {
        if !vault_code_enabled(&self.enabled_map, &self.vault_root, id, path) {
            return RunState::Off;
        }
        match self.approved_text(approvals, id, path) {
            Some(text) if indexed == text || indexed == strip_bom(&text) => RunState::Running,
            _ => RunState::Approval,
        }
    }

    /// Finds every extension — built in, or in the notebook — and decides what of it may be
    /// loaded. Runs no extension code: a page is only parsed.
    fn discover(&self, inputs: &LoadInputs) -> Vec<Candidate> {
        let approvals = parse_approvals(&inputs.approvals);

        // Special-folder WASM plugin notes (`Plugins/` / `Wtyczki/` / `Erweiterungen/`) and
        // Luau extension pages, each with its state on this device.
        let mut wasm_notes: Vec<(
            brulion_wasm_plugins::WasmPluginPage,
            RunState,
            Option<Vec<u8>>,
        )> = Vec::new();
        let mut pages: Vec<(PageExtension, RunState)> = Vec::new();
        {
            let idx = self.index.borrow();
            let mut paths: Vec<_> = idx.paths().iter().cloned().collect();
            paths.sort();
            for shared in &paths {
                let path: &str = shared.as_ref();
                let Some(note) = idx.note(path) else {
                    continue;
                };
                let content_arc = idx.content(path);
                let content = content_arc.as_deref().unwrap_or("");
                if is_wasm_plugin_page(path, note, content) {
                    let mut wp = read_wasm_plugin_page(path, note, content);
                    let companion = match &wp.payload {
                        WasmPayloadSource::CompanionFile(rel) => Some(rel.as_str()),
                        _ => None,
                    };
                    let (state, companion_bytes) = match self.wasm_note_code_state(
                        &approvals,
                        &format!("wasm:{path}"),
                        path,
                        content,
                        companion,
                    ) {
                        WasmCodeApproval::Off => (RunState::Off, None),
                        WasmCodeApproval::Approval => (RunState::Approval, None),
                        WasmCodeApproval::Blocked(err) => {
                            wp.problems.push(err);
                            (RunState::Blocked, None)
                        }
                        WasmCodeApproval::Running { companion_bytes } => {
                            if let Some(bytes) = &companion_bytes
                                && let Err(err) = wp.verify_bytes(bytes)
                            {
                                wp.problems.push(err);
                                (RunState::Blocked, None)
                            } else {
                                (RunState::Running, companion_bytes)
                            }
                        }
                    };
                    wasm_notes.push((wp, state, companion_bytes));
                    continue;
                }
                if !is_property_extension_page(note) {
                    continue;
                }
                if !is_extension_page(note) && extension_code(content).blocks == 0 {
                    continue;
                }
                let state =
                    self.note_code_state(&approvals, &format!("page:{path}"), path, content);
                pages.push((read_page_extension(path, note, content), state));
            }
        }

        // A page that replaces a built-in (`overrides::`, or the built-in's own name) takes its
        // place only when the page itself may run and the built-in is on: one page per built-in,
        // a WASM note before a Luau page, the first by path.
        let mut wasm_shadows: HashMap<
            String,
            (brulion_wasm_plugins::WasmPluginPage, Option<Vec<u8>>),
        > = HashMap::new();
        let mut luau_shadows: HashMap<String, PageExtension> = HashMap::new();
        let mut user: Vec<Candidate> = Vec::new();

        for (wp, own_state, verified_companion) in wasm_notes {
            let id = format!("wasm:{}", wp.path);
            let target = if wp.overrides.is_empty() {
                builtin_for(&wp.id)
            } else {
                builtin_for(&wp.overrides)
            };
            let mut errors = wp.problems.clone();
            let mut state = own_state;
            let mut runs_as = None;
            let mut code = None;
            let mut key = String::new();
            if !target.is_empty() {
                if state == RunState::Running {
                    if !builtin_enabled(&self.enabled_map, &target) {
                        state = RunState::Blocked;
                        errors.push(format!(
                            "The built-in extension \"{target}\" it replaces is switched off."
                        ));
                    } else if let Entry::Vacant(slot) = wasm_shadows.entry(target.clone()) {
                        runs_as = Some(target.clone());
                        slot.insert((wp.clone(), verified_companion));
                    } else {
                        state = RunState::Blocked;
                        errors.push(format!(
                            "Another page already replaces the built-in extension \"{target}\"."
                        ));
                    }
                }
            } else if state == RunState::Running {
                let bytes = match &wp.payload {
                    WasmPayloadSource::Embedded { bytes, .. } => Some(bytes.clone()),
                    WasmPayloadSource::CompanionFile(_) => verified_companion,
                    WasmPayloadSource::Missing => None,
                };
                if let Some(bytes) = bytes {
                    let hash = if wp.hash.is_empty() {
                        wasm_plugin_hash(&bytes, &wp.permissions)
                    } else {
                        wp.hash.clone()
                    };
                    key = format!("wasm:{hash}");
                    code = Some(ExtCode::Wasm(Box::new(
                        WasmPlugin::new(id.clone(), bytes)
                            .named(wp.title.clone())
                            .permissions(wp.permissions.clone()),
                    )));
                }
            }
            let description = if wp.description.is_empty() {
                match self.locale.as_str() {
                    "pl" => "Wtyczka WebAssembly z folderu Wtyczki/ (WASM)".to_owned(),
                    "de" => "WebAssembly-Plugin aus dem Plugin-Ordner (WASM)".to_owned(),
                    _ => "WebAssembly plugin note (WASM)".to_owned(),
                }
            } else {
                wp.description
            };
            user.push(Candidate {
                meta: LoadedExtensionMeta {
                    id,
                    name: wp.title,
                    description,
                    builtin: false,
                    permissions: wp.permissions,
                    path: Some(wp.path),
                    errors,
                    alias: wp.id,
                    state,
                    runs_as,
                    live: None,
                },
                code,
                key,
            });
        }

        for (page, own_state) in pages {
            let id = format!("page:{}", page.path);
            let target = if page.blocks == 0 {
                String::new()
            } else if page.overrides.is_empty() {
                builtin_for(&page.id)
            } else {
                builtin_for(&page.overrides)
            };
            let mut errors = page.problems.clone();
            let mut state = own_state;
            let mut runs_as = None;
            let mut code = None;
            let mut key = String::new();
            if !target.is_empty() {
                if state == RunState::Running {
                    if !builtin_enabled(&self.enabled_map, &target) {
                        state = RunState::Blocked;
                        errors.push(format!(
                            "The built-in extension \"{target}\" it replaces is switched off."
                        ));
                    } else if wasm_shadows.contains_key(&target)
                        || luau_shadows.contains_key(&target)
                    {
                        state = RunState::Blocked;
                        errors.push(format!(
                            "Another page already replaces the built-in extension \"{target}\"."
                        ));
                    } else {
                        runs_as = Some(target.clone());
                        luau_shadows.insert(target, page.clone());
                    }
                }
            } else if state == RunState::Running && page.blocks > 0 {
                let mut ext = page.extension();
                ext.id = id.clone();
                key = format!("page:{}", page.hash);
                code = Some(ExtCode::Luau(Box::new(ext)));
            }
            let description = if page.description.is_empty() {
                match self.locale.as_str() {
                    "pl" => "Rozszerzenie ze strony notesu (Luau)".to_owned(),
                    "de" => "Notizbuch-Erweiterung (Luau)".to_owned(),
                    _ => "Notebook page extension (Luau)".to_owned(),
                }
            } else {
                page.description
            };
            user.push(Candidate {
                meta: LoadedExtensionMeta {
                    id,
                    name: page.title,
                    description,
                    builtin: false,
                    permissions: page.permissions,
                    path: Some(page.path),
                    errors,
                    alias: page.id,
                    state,
                    runs_as,
                    live: None,
                },
                code,
                key,
            });
        }

        // Standalone `.luau` files of the notebook.
        for (path, _, _) in &inputs.code_files {
            if !path.to_ascii_lowercase().ends_with(".luau") {
                continue;
            }
            let id = format!("file:{path}");
            let file_name = path.rsplit('/').next().unwrap_or(path);
            let stem = file_name
                .get(..file_name.len().saturating_sub(".luau".len()))
                .unwrap_or(file_name);
            let mut state = RunState::Off;
            let mut code = None;
            let mut key = String::new();
            let mut permissions = Vec::new();
            let mut description = format!("Luau script ({path})");
            if vault_code_enabled(&self.enabled_map, &self.vault_root, &id, path) {
                state = RunState::Approval;
                if let Some(text) = self.approved_text(&approvals, &id, path) {
                    let source = strip_bom(&text).to_owned();
                    state = RunState::Running;
                    permissions = parse_luau_file_permissions(&source);
                    let desc = parse_luau_file_description(&source);
                    if !desc.is_empty() {
                        description = desc;
                    }
                    key = format!("file:{}", source_fingerprint(&source));
                    code = Some(ExtCode::Luau(Box::new(
                        Extension::new(id.clone(), source)
                            .permissions(permissions.clone())
                            .named(stem.to_owned()),
                    )));
                }
            }
            user.push(Candidate {
                meta: LoadedExtensionMeta {
                    id,
                    name: stem.to_owned(),
                    description,
                    builtin: false,
                    permissions,
                    path: Some(path.clone()),
                    errors: Vec::new(),
                    alias: extension_id(stem),
                    state,
                    runs_as: None,
                    live: None,
                },
                code,
                key,
            });
        }

        // The 4 built-ins (silownia, asystent, nawyki, fiszki), each from the first of: the
        // page that replaces it, its source edited on this device, its compiled WASM plugin,
        // its Luau source.
        let mut out: Vec<Candidate> = Vec::new();
        for builtin in builtin_extensions() {
            let id = builtin.extension.id.clone();
            let name = builtin_name(&id, &self.locale);
            let mut meta = LoadedExtensionMeta {
                id: id.clone(),
                name: name.clone(),
                description: builtin_description(&id, &self.locale),
                builtin: true,
                permissions: builtin.extension.permissions.clone(),
                path: None,
                errors: Vec::new(),
                alias: String::new(),
                state: RunState::Running,
                runs_as: None,
                live: None,
            };
            if !builtin_enabled(&self.enabled_map, &id) {
                meta.state = RunState::Off;
                out.push(Candidate {
                    meta,
                    code: None,
                    key: String::new(),
                });
                continue;
            }
            let override_rel = format!("{EXT_OVERRIDE_DIR_REL}/{id}.luau");
            let edited = inputs
                .overrides
                .iter()
                .find(|(builtin_id, _)| *builtin_id == id)
                .map(|(_, source)| source.as_str())
                .filter(|source| {
                    !source.trim().is_empty()
                        && Some(*source) != builtin.extension.embedded_source
                        && is_text_approved(&approvals, &id, &override_rel, source)
                });
            let (code, key) = if let Some((wp, verified_companion)) = wasm_shadows.remove(&id) {
                if !wp.description.is_empty() {
                    meta.description = wp.description.clone();
                }
                meta.path = Some(wp.path.clone());
                meta.permissions = wp.permissions.clone();
                meta.errors.extend(wp.problems.clone());
                let bytes = match &wp.payload {
                    WasmPayloadSource::Embedded { bytes, .. } => Some(bytes.clone()),
                    WasmPayloadSource::CompanionFile(_) => verified_companion,
                    WasmPayloadSource::Missing => None,
                };
                match bytes {
                    Some(bytes) => {
                        let hash = if wp.hash.is_empty() {
                            wasm_plugin_hash(&bytes, &wp.permissions)
                        } else {
                            wp.hash.clone()
                        };
                        let mut plugin = WasmPlugin::new(id.clone(), bytes)
                            .named(name.clone())
                            .permissions(wp.permissions.clone());
                        plugin.data = builtin.extension.data.clone();
                        let key = format!("shadow-wasm:{}:{hash}", wp.path);
                        (Some(ExtCode::Wasm(Box::new(plugin))), key)
                    }
                    None => {
                        meta.errors
                            .push(format!("{name}: missing WASM binary payload"));
                        (None, String::new())
                    }
                }
            } else if let Some(page) = luau_shadows.remove(&id) {
                let mut ext = page.extension();
                ext.id = id.clone();
                ext.data = builtin.extension.data.clone();
                if !page.description.is_empty() {
                    meta.description = page.description.clone();
                }
                meta.path = Some(page.path.clone());
                meta.permissions = ext.permissions.clone();
                meta.errors.extend(page.problems.clone());
                let key = format!("shadow-luau:{}:{}", page.path, page.hash);
                (Some(ExtCode::Luau(Box::new(ext))), key)
            } else if let Some(source) = edited {
                meta.path = Some(format!("{EXT_OVERRIDE_DIR_REL}/{id}.luau"));
                let ext = Extension {
                    id: id.clone(),
                    source: source.to_owned(),
                    permissions: builtin.extension.permissions.clone(),
                    data: builtin.extension.data.clone(),
                    name: name.clone(),
                    ..Extension::default()
                };
                let key = format!("edited:{}", source_fingerprint(source));
                (Some(ExtCode::Luau(Box::new(ext))), key)
            } else {
                (
                    Some(ExtCode::Builtin(Box::new(builtin.extension))),
                    "builtin".to_owned(),
                )
            };
            out.push(Candidate { meta, code, key });
        }
        out.extend(user);
        for spec in self.live_overrides.values() {
            let ext = Extension::new(spec.id.clone(), spec.source.clone())
                .permissions(spec.permissions.clone())
                .named(spec.title.clone());
            let key = live_key(&spec.source, &spec.permissions);
            if let Some(existing) = out.iter_mut().find(|c| c.meta.is_named(&spec.id)) {
                // It runs under the id of what it shadows, as the lists and the calls name it.
                let ext = Extension {
                    id: existing.meta.id.clone(),
                    ..ext
                };
                existing.meta.live = Some((spec.id.clone(), spec.who.clone()));
                existing.meta.runs_as = None;
                existing.meta.name = spec.title.clone();
                existing.meta.permissions = spec.permissions.clone();
                existing.meta.state = RunState::Running;
                existing.meta.errors.clear();
                existing.code = Some(ExtCode::Luau(Box::new(ext)));
                existing.key = key;
            } else {
                out.push(Candidate {
                    meta: LoadedExtensionMeta {
                        id: spec.id.clone(),
                        name: spec.title.clone(),
                        description: "Live extension (IPC)".to_owned(),
                        builtin: false,
                        permissions: spec.permissions.clone(),
                        path: None,
                        errors: Vec::new(),
                        alias: String::new(),
                        state: RunState::Running,
                        runs_as: None,
                        live: Some((spec.id.clone(), spec.who.clone())),
                    },
                    code: Some(ExtCode::Luau(Box::new(ext))),
                    key,
                });
            }
        }
        out
    }

    /// Drops `id` from the engines and forgets what was kept for it.
    fn unload_extension(&mut self, id: &str) {
        self.loaded.remove(id);
        self.failed.remove(id);
        self.wasm_engine.unload(id);
        self.engine.unload(id);
        self.reactions.forget(id);
        self.last_view_params.retain(|(ext, _), _| ext != id);
        self.last_rendered_views.retain(|(ext, _), _| ext != id);
        self.suspended_meta.retain(|_, (ext, _)| ext != id);
        self.parked.borrow_mut().retain(|_, p| p.extension != id);
        self.ai_calls
            .retain(|_, waiting| waiting.call.extension != id);
    }

    /// Runs `code`'s top level in its engine.
    fn load_code(&mut self, name: &str, code: ExtCode, key: String) -> LoadedRecord {
        let (result, permissions) = match code {
            ExtCode::Luau(ext) => (self.engine.load(&ext), ext.permissions),
            ExtCode::Wasm(plugin) => (self.wasm_engine.load(&plugin), plugin.permissions),
            ExtCode::Builtin(ext) => match builtin_wasm_plugin(&ext.id) {
                Some(mut plugin) => {
                    plugin.name = name.to_owned();
                    (self.wasm_engine.load(&plugin), plugin.permissions)
                }
                None => (self.engine.load(&ext), ext.permissions),
            },
        };
        LoadedRecord {
            key,
            permissions,
            error: (!result.ok()).then(|| {
                if result.error.is_empty() {
                    format!("{name}: load failed ({})", result.status.name())
                } else {
                    result.error
                }
            }),
        }
    }

    /// Makes the engines hold exactly the candidates' code: what is no longer wanted, or
    /// wanted in another version, is unloaded first; what is already loaded in the wanted
    /// version stays untouched. Failed extension loads are NEVER inserted into `self.loaded` as
    /// `"running"`.
    fn apply_candidates(&mut self, candidates: Vec<Candidate>) {
        self.begin_call();

        let stale: Vec<String> = self
            .loaded
            .iter()
            .filter(|(id, record)| {
                !candidates
                    .iter()
                    .any(|c| c.code.is_some() && c.meta.id == **id && c.key == record.key)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in stale {
            self.unload_extension(&id);
        }

        self.failed.retain(|id, record| {
            candidates
                .iter()
                .any(|c| c.code.is_some() && c.meta.id == *id && c.key == record.key)
        });

        let mut metas = Vec::with_capacity(candidates.len());
        for Candidate {
            mut meta,
            code,
            key,
        } in candidates
        {
            if let Some(code) = code {
                if let Some(record) = self.loaded.get(&meta.id) {
                    meta.permissions.clone_from(&record.permissions);
                    meta.errors.extend(record.error.clone());
                } else if let Some(record) = self.failed.get(&meta.id) {
                    meta.state = RunState::Error;
                    meta.permissions.clone_from(&record.permissions);
                    meta.errors.extend(record.error.clone());
                } else {
                    let record = self.load_code(&meta.name, code, key);
                    if record.error.is_some() {
                        // Unload any partial registration and keep failed extensions out of `loaded`.
                        self.wasm_engine.unload(&meta.id);
                        self.engine.unload(&meta.id);
                        meta.state = RunState::Error;
                        meta.permissions.clone_from(&record.permissions);
                        meta.errors.extend(record.error.clone());
                        self.failed.insert(meta.id.clone(), record);
                    } else {
                        meta.permissions.clone_from(&record.permissions);
                        self.loaded.insert(meta.id.clone(), record);
                    }
                }
            }
            metas.push(meta);
        }
        self.meta = metas;
        let mut titles = self.ext_titles.borrow_mut();
        titles.clear();
        titles.insert(CONSOLE_EXT_ID.to_owned(), "Luau console".to_owned());
        for m in &self.meta {
            titles.insert(m.id.clone(), m.name.clone());
            if let Some(runs_as) = &m.runs_as {
                titles.insert(runs_as.clone(), m.name.clone());
            }
        }
    }

    /// Collects the declarative `brulion.app.*` overlay registered by running Luau extensions
    /// (contributions, theme CSS variables, input rules, tag styles, view replacements, and view
    /// destinations) so it can be pushed into `AppShell::set_host_extension_overlay`.
    fn collect_host_overlay(&self, dark: bool) -> ExtensionAppOverlayDto {
        let mut out = ExtensionAppOverlayDto::default();
        let ext_title = |ext_id: &str| -> String {
            self.meta
                .iter()
                .find(|m| m.id == ext_id)
                .map_or_else(|| ext_id.to_owned(), |m| m.name.clone())
        };

        for view in self.engine.views() {
            if view.extension == CONSOLE_EXT_ID || !self.loaded.contains_key(&view.extension) {
                continue;
            }
            let title = ext_title(&view.extension);
            out.destinations.push(ExtensionDestinationDto {
                extension: view.extension.clone(),
                extension_title: one_line_label(&title, &view.extension),
                view_id: view.name.clone(),
                label: one_line_label(&view.label, &title),
                icon: if view.icon.is_empty() {
                    "puzzle".to_owned()
                } else {
                    view.icon.clone()
                },
            });
        }

        // The built-ins that run a page's code or live code (their device's own edit is no such).
        out.replaced = self
            .meta
            .iter()
            .filter(|m| m.builtin && self.loaded.contains_key(&m.id))
            .filter(|m| {
                let path = m.path.as_deref();
                m.live.is_some() || path.is_some_and(|p| !p.starts_with(EXT_OVERRIDE_DIR_REL))
            })
            .map(|m| m.id.clone())
            .collect();

        // The commands of what runs in the Luau engine or in a built-in's place (the shell knows
        // the compiled plugins' own), and which extensions those are.
        let commands = self.all_commands();
        let mut told = self.engine.extensions();
        told.extend(
            out.replaced
                .iter()
                .filter(|id| !self.engine.is_loaded(id))
                .cloned(),
        );
        for id in told {
            if id == CONSOLE_EXT_ID || !self.loaded.contains_key(&id) {
                continue;
            }
            out.commands.extend(palette_commands(
                &id,
                &ext_title(&id),
                commands.iter().filter(|c| c.extension == id),
            ));
            out.running.push(id);
        }
        out.live = self
            .meta
            .iter()
            .filter(|m| m.live.is_some())
            .map(|m| m.id.clone())
            .collect();

        for c in self.engine.contributions("") {
            if c.extension == CONSOLE_EXT_ID || !self.loaded.contains_key(&c.extension) {
                continue;
            }
            let title = ext_title(&c.extension);
            out.contributions
                .push(luau_contribution_to_dto(&c.extension, &title, &c));
        }

        for theme_info in self.engine.themes() {
            if theme_info.extension == CONSOLE_EXT_ID
                || !self.loaded.contains_key(&theme_info.extension)
            {
                continue;
            }
            for (k, v) in
                brulion_app_shell::theme::theme_layer_css_variables(&theme_info.layer, dark)
            {
                out.theme_var_owners
                    .insert(k.clone(), theme_info.extension.clone());
                out.theme_vars.insert(k, v);
            }
        }

        for rule in self.engine.input_rules() {
            if rule.extension == CONSOLE_EXT_ID || !self.loaded.contains_key(&rule.extension) {
                continue;
            }
            out.input_rules.push(ExtensionInputRuleDto {
                extension: rule.extension,
                r#match: rule.match_text,
                replace: rule.replace,
                word: rule.word,
            });
        }

        for style in self.engine.tag_styles() {
            if style.extension == CONSOLE_EXT_ID || !self.loaded.contains_key(&style.extension) {
                continue;
            }
            out.tag_styles.push(ExtensionTagStyleDto {
                extension: style.extension,
                tag: style.tag,
                tint: style.tint,
                fill: style.fill,
                bar: style.bar,
            });
        }

        for rep in self.engine.view_replacements() {
            let norm = brulion_app_shell::normalize_replaceable_view_id(&rep.builtin);
            if rep.extension == CONSOLE_EXT_ID
                || !self.loaded.contains_key(&rep.extension)
                || matches!(norm, "settings" | "extensions")
            {
                continue;
            }
            let title = ext_title(&rep.extension);
            out.view_replacements.retain(|existing| {
                brulion_app_shell::normalize_replaceable_view_id(&existing.builtin) != norm
            });
            out.view_replacements.push(ExtensionViewReplacementDto {
                extension: rep.extension,
                extension_title: title,
                builtin: rep.builtin,
                view: rep.view,
                params: brulion_app_shell::variant_map_to_json_map(&rep.params),
            });
        }

        out
    }

    /// The id to call `raw_id` by in the engines — or why it may not be called: it is switched
    /// off, waits for approval, or is not there. Takes an id of the list, a macro's short id
    /// and the built-ins' other names.
    fn runnable_id(&self, raw_id: &str) -> Result<String, Denied> {
        let wanted = canonical_ext_id(raw_id.trim());
        let found = self.meta.iter().find(|m| m.id == wanted).or_else(|| {
            self.meta
                .iter()
                .filter(|m| !m.alias.is_empty() && m.alias == wanted)
                .min_by_key(|m| m.state != RunState::Running)
        });
        let Some(meta) = found else {
            return Err(Denied {
                state: "unknown",
                message: format!("Extension \"{wanted}\" is not installed in this notebook."),
            });
        };
        match meta.state {
            RunState::Running => {
                let run_id = meta.runs_as.clone().unwrap_or_else(|| meta.id.clone());
                if self.loaded.contains_key(&run_id) {
                    Ok(run_id)
                } else {
                    Err(Denied {
                        state: "error",
                        message: format!("Extension \"{}\" has no code to run.", meta.name),
                    })
                }
            }
            RunState::Off => Err(Denied {
                state: "off",
                message: format!(
                    "Extension \"{}\" is switched off on this device.",
                    meta.name
                ),
            }),
            RunState::Approval => Err(Denied {
                state: "approval",
                message: format!(
                    "Extension \"{}\" requires approval on this device before it can run.",
                    meta.name
                ),
            }),
            RunState::Blocked => Err(Denied {
                state: "blocked",
                message: meta.errors.last().cloned().unwrap_or_else(|| {
                    format!("Extension \"{}\" cannot run on this device.", meta.name)
                }),
            }),
            RunState::Error => Err(Denied {
                state: "error",
                message: meta
                    .errors
                    .last()
                    .cloned()
                    .unwrap_or_else(|| format!("Extension \"{}\" failed to load.", meta.name)),
            }),
        }
    }

    fn all_commands(&self) -> Vec<brulion_extensions::CommandInfo> {
        let mut out = self.wasm_engine.commands();
        out.extend(self.engine.commands());
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    fn all_views(&self) -> Vec<ViewInfo> {
        let mut out = self.wasm_engine.views();
        out.extend(self.engine.views());
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    fn list_dto(&self) -> ExtVmListDto {
        let all_commands = self.all_commands();
        let all_views = self.all_views();

        let extensions = self
            .meta
            .iter()
            .map(|m| {
                let commands: Vec<ExtensionCommandRefDto> = all_commands
                    .iter()
                    .filter(|c| c.extension == m.id && c.is_offered())
                    .take(MAX_PALETTE_COMMANDS)
                    .map(|c| ExtensionCommandRefDto {
                        id: c.name.clone(),
                        label: one_line_label(&c.label, &c.name),
                    })
                    .collect();

                let mut ext_views: Vec<&ViewInfo> =
                    all_views.iter().filter(|v| v.extension == m.id).collect();
                ext_views.sort_by(|a, b| {
                    view_sort_priority(&m.id, &a.name)
                        .cmp(&view_sort_priority(&m.id, &b.name))
                        .then_with(|| a.name.cmp(&b.name))
                });
                let views: Vec<ExtensionViewRefDto> = ext_views
                    .into_iter()
                    .map(|v| ExtensionViewRefDto {
                        id: v.name.clone(),
                        title: localized_view_title(&m.id, v, &self.locale),
                    })
                    .collect();

                let mut errors = m.errors.clone();
                if m.state == RunState::Approval {
                    errors.push(format!(
                        "Extension \"{}\" requires approval on this device before it can run.",
                        m.name
                    ));
                }

                let runs_as = m.runs_as.as_ref().unwrap_or(&m.id);
                ExtensionRuntimeDto {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    description: m.description.clone(),
                    builtin: m.builtin,
                    enabled: m.state == RunState::Running,
                    state: m.state.name().to_owned(),
                    permissions: m.permissions.clone(),
                    path: m.path.clone(),
                    commands,
                    views,
                    errors,
                    hooks: self
                        .reactions
                        .hooks()
                        .iter()
                        .filter(|h| h.extension == *runs_as)
                        .map(|h| h.event.clone())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                    reactions_stopped: self.stopped.get(runs_as).cloned(),
                    live: m.live.as_ref().map(|(_, who)| one_line_label(who, "agent")),
                }
            })
            .collect();

        ExtVmListDto {
            available: true,
            vm_version: format!("{} + {}", WasmEngine::version(), Engine::version()),
            extensions,
            active_vault_path: Some(self.vault_root.clone()),
        }
    }

    fn render_view(
        &mut self,
        extension_id: &str,
        requested_view: Option<&str>,
        params_json: Option<&JsonValue>,
    ) -> ExtViewResultDto {
        let started = Instant::now();
        self.begin_call();

        let run_id = match self.runnable_id(extension_id) {
            Ok(id) => id,
            Err(denied) => {
                let shown = extension_id.trim();
                return ExtViewResultDto {
                    extension_id: shown.to_owned(),
                    view_id: requested_view.unwrap_or_default().to_owned(),
                    title: shown.to_owned(),
                    root: ExtNodeDto::Alert {
                        title: shown.to_owned(),
                        text: denied.message.clone(),
                        tone: "warning".to_owned(),
                    },
                    logs: Vec::new(),
                    elapsed_ms: elapsed_ms_since(started),
                    timer: None,
                    error: Some(denied.message),
                };
            }
        };
        let ext_id = run_id.as_str();
        let all_views = self.all_views();
        let Some(view_id) = resolve_view_id(ext_id, requested_view, &all_views) else {
            return ExtViewResultDto {
                extension_id: ext_id.to_owned(),
                view_id: requested_view.unwrap_or_default().to_owned(),
                title: ext_id.to_owned(),
                root: ExtNodeDto::Empty {
                    title: ext_id.to_owned(),
                    text: format!("Extension \"{ext_id}\" has no registered view."),
                    icon: String::new(),
                },
                logs: Vec::new(),
                elapsed_ms: elapsed_ms_since(started),
                timer: None,
                error: Some(format!("No view registered for extension \"{ext_id}\"")),
            };
        };

        if self.is_parked_for_model(ext_id) {
            return self.last_rendered_view(ext_id, &view_id);
        }

        let mut params = VariantMap::new();
        params.insert("shown".into(), vtext("page"));
        json_object_into_variant_map(params_json, &mut params);
        self.last_view_params
            .insert((ext_id.to_owned(), view_id.clone()), params.clone());

        let is_wasm = self.wasm_engine.is_loaded(ext_id);
        let result = if is_wasm {
            self.wasm_engine.render(ext_id, &view_id, &params)
        } else {
            self.engine.render(ext_id, &view_id, &params)
        };
        self.apply_timer_calls();
        let (logs, mut timer) = {
            let cap = self.capture.borrow();
            (cap.logs.clone(), cap.last_timer.clone())
        };
        if timer.is_none() {
            timer = self
                .timers
                .active_for(ext_id, (self.wall_now_ms.borrow())())
                .map(|(remaining, spec)| ExtTimerDto {
                    extension_id: ext_id.to_owned(),
                    seconds: remaining,
                    label: spec.label.clone(),
                    message: spec.message.clone(),
                });
        }

        if !result.ok() {
            if result.status == Status::Suspended {
                if is_wasm {
                    self.wasm_engine.cancel_call(result.call);
                } else {
                    self.engine.cancel_call(result.call);
                }
            }
            let err_msg = if result.error.is_empty() {
                format!("View failed with status: {}", result.status.name())
            } else {
                result.error
            };
            return ExtViewResultDto {
                extension_id: ext_id.to_owned(),
                view_id,
                title: ext_id.to_owned(),
                root: ExtNodeDto::Alert {
                    title: ext_id.to_owned(),
                    text: err_msg.clone(),
                    tone: "danger".to_owned(),
                },
                logs,
                elapsed_ms: elapsed_ms_since(started),
                timer,
                error: Some(err_msg),
            };
        }

        let lines = parse_view(&result.value.to_map());
        let root = view_lines_to_ast(&lines);
        let fallback_title = self
            .meta
            .iter()
            .find(|m| m.id == ext_id)
            .map_or_else(|| ext_id.to_owned(), |m| m.name.clone());
        let title = extract_view_title(&root, &fallback_title);

        let dto = ExtViewResultDto {
            extension_id: ext_id.to_owned(),
            view_id: view_id.clone(),
            title,
            root,
            logs,
            elapsed_ms: elapsed_ms_since(started),
            timer,
            error: None,
        };
        self.last_rendered_views
            .insert((ext_id.to_owned(), view_id), dto.clone());
        dto
    }

    /// Starts an action of a view; how far it came.
    fn start_action(
        &mut self,
        extension_id: &str,
        requested_view: Option<&str>,
        action_id: &str,
        payload: Option<&JsonValue>,
        form_state: Option<&JsonValue>,
    ) -> CallStep {
        let started = Instant::now();
        self.begin_call();
        let refused = |view: ExtViewResultDto, error: String| {
            CallStep::Done(CallDone::Action(Box::new(ExtActionResultDto {
                ok: false,
                view,
                toast: None,
                toast_tone: None,
                mutated_paths: Vec::new(),
                open_page: None,
                question: None,
                error: Some(error),
                app_actions: Vec::new(),
            })))
        };

        let ext_id = match self.callable_id(extension_id) {
            Ok(id) => id,
            Err(denied) => {
                let view = self.render_view(extension_id, requested_view, None);
                return refused(view, denied.message);
            }
        };
        let all_views = self.all_views();
        let Some(view_id) = resolve_view_id(&ext_id, requested_view, &all_views) else {
            let view = self.render_view(&ext_id, requested_view, None);
            let err = format!("No view registered for extension \"{ext_id}\"");
            return refused(view, err);
        };

        // Merge static default payload first, then user-entered form_state so live form inputs win.
        let mut args = VariantMap::new();
        json_object_into_variant_map(payload, &mut args);
        json_object_into_variant_map(form_state, &mut args);

        let is_wasm = self.wasm_engine.is_loaded(&ext_id);
        let result = if is_wasm {
            self.wasm_engine
                .act(&ext_id, &view_id, action_id.trim(), &args)
        } else {
            self.engine.act(&ext_id, &view_id, action_id.trim(), &args)
        };
        self.go_on(
            result,
            OpenCall {
                extension: ext_id,
                origin: CallOrigin::Action { view_id },
                is_wasm,
                started,
                answers: GivenAnswers {
                    args,
                    ..GivenAnswers::default()
                },
                done: CallCapture::default(),
                ai_rounds: 0,
            },
        )
    }

    /// Starts a command; how far it came. `page`: the name of the page on screen (`ctx.page`).
    fn start_command(
        &mut self,
        extension_id: &str,
        command_id: &str,
        args_json: Option<&JsonValue>,
        page: Option<&str>,
    ) -> CallStep {
        let started = Instant::now();
        self.begin_call();

        let ext_id = match self.callable_id(extension_id) {
            Ok(id) => id,
            Err(denied) => {
                return CallStep::Done(CallDone::Command(Box::new(ExtCommandResultDto::failed(
                    started,
                    denied.message,
                ))));
            }
        };
        let cmd_id = command_id.trim();

        let mut arg_map = VariantMap::new();
        json_object_into_variant_map(args_json, &mut arg_map);

        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(page.unwrap_or_default()));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert("args".into(), Variant::Map(arg_map.clone()));

        let is_wasm = self.wasm_engine.is_loaded(&ext_id);
        let result = if is_wasm {
            // (A plugin is in one call at a time, and the user went on without answering it.)
            self.cancel_questions(|asking| asking == ext_id);
            self.wasm_engine.run_command(&ext_id, cmd_id, &ctx)
        } else {
            self.engine.run_command(&ext_id, cmd_id, &ctx)
        };
        self.go_on(
            result,
            OpenCall {
                extension: ext_id,
                origin: CallOrigin::Command,
                is_wasm,
                started,
                answers: GivenAnswers {
                    args: arg_map,
                    ..GivenAnswers::default()
                },
                done: CallCapture::default(),
                ai_rounds: 0,
            },
        )
    }

    /// The answer `answer` of the model to the call `ticket` waits with; `None` when that call is
    /// gone, or a reaction's that may not run any more.
    /// `switches`: [`ReactionFeed::switches`] when the app was asked whether it may be used.
    fn answer_model(&mut self, ticket: u64, answer: VariantMap, switches: u64) -> Option<CallStep> {
        let asked = &self.ai_calls.get(&ticket)?.call.origin;
        if matches!(asked, CallOrigin::Reaction { .. })
            && !self.feed.may_use_answer(&self.notebook(), switches)
        {
            self.give_up_model(ticket);
            return None;
        }
        let waiting = self.ai_calls.remove(&ticket)?;
        self.begin_call();
        let is_reaction = matches!(waiting.call.origin, CallOrigin::Reaction { .. });
        {
            let mut writes = self.reaction_writes.borrow_mut();
            (writes.counting, writes.made) = (is_reaction, false);
        }
        let result = self.resume_engine_call(
            waiting.call.is_wasm,
            waiting.engine_call,
            &Variant::Map(answer),
        );
        let depth = waiting.call.depth_of_writes();
        let mut step = self.go_on(result, waiting.call);
        self.reaction_writes.borrow_mut().counting = false;
        self.stop_reactions();
        self.settle(depth);
        if let CallStep::Done(CallDone::Reaction(done)) = &mut step {
            done.notices.append(&mut self.untold);
        }
        Some(step)
    }

    /// Drops a call nobody will answer any more.
    fn give_up_model(&mut self, ticket: u64) {
        if let Some(waiting) = self.ai_calls.remove(&ticket) {
            self.cancel_engine_call(waiting.call.is_wasm, waiting.engine_call);
            if matches!(waiting.call.origin, CallOrigin::Reaction { .. }) {
                self.console_line("error", AI_REACTION_ENDED, &waiting.call.extension);
            }
        }
    }

    /// Cancels the questions for the user that the extensions `of` ask: nobody can answer them
    /// any more.
    fn cancel_questions(&mut self, of: impl Fn(&str) -> bool) {
        let mut cancelled = Vec::new();
        self.suspended_meta.retain(|&question, (extension, _)| {
            let kept = !of(extension);
            if !kept {
                cancelled.push(question);
            }
            kept
        });
        for (call, is_wasm) in cancelled {
            self.cancel_engine_call(is_wasm, call);
        }
    }

    /// The session closes: what its reactions wrote and showed counts on when the notebook is
    /// opened again within the hour.
    fn keep_spent(&self, shared: &SharedVmState) {
        let spent = (self.reaction_writes.take(), self.shown.take());
        let mut all = shared.spent.lock().unwrap_or_else(|e| e.into_inner());
        all.insert(self.vault_root.clone(), spent);
    }

    /// A call begins, or goes on ([`Self::unpark`] brings back what it knew).
    fn begin_call(&self) {
        self.capture.borrow_mut().reset_call();
        self.seen.take();
    }

    /// The call `call` waits for an answer from here on, maybe for minutes.
    fn park(&self, extension: &str, is_wasm: bool, call: i64) {
        let index = self.index.borrow();
        let paths = index.paths();
        let texts = paths.iter();
        let texts = texts.filter_map(|path| Some((path.clone(), index.content(path)?)));
        let parked = Parked {
            extension: extension.to_owned(),
            texts: texts.collect(),
            names: index.names_now(),
            seen: self.seen.take(),
        };
        self.parked.borrow_mut().insert((call, is_wasm), parked);
    }

    /// … and goes on: what others changed meanwhile it has to read again before it writes over it.
    fn unpark(&self, is_wasm: bool, call: i64) {
        let Some(parked) = self.parked.borrow_mut().remove(&(call, is_wasm)) else {
            return;
        };
        let index = self.index.borrow();
        let mut seen = parked.seen;
        seen.others_changed_names(parked.names, &index.names_now());
        for path in index.paths().iter() {
            let now = index.content(path);
            if now.as_deref() != parked.texts.get(path).map(|text| &**text) {
                seen.read_again.insert(path.to_string());
            }
        }
        self.seen.replace(seen);
    }

    fn cancel_engine_call(&self, is_wasm: bool, call: i64) {
        self.parked.borrow_mut().remove(&(call, is_wasm));
        if is_wasm {
            self.wasm_engine.cancel_call(call);
        } else {
            self.engine.cancel_call(call);
        }
    }

    fn resume_engine_call(&self, is_wasm: bool, call: i64, answer: &Variant) -> CallResult {
        self.unpark(is_wasm, call);
        if is_wasm {
            self.wasm_engine.resume_call(call, answer)
        } else {
            self.engine.resume_call(call, answer)
        }
    }

    /// The id to call `raw_id` by ([`Self::runnable_id`]), unless it is a WASM plugin whose
    /// instance is parked in a call that waits for the model: it cannot be entered again before.
    fn callable_id(&self, raw_id: &str) -> Result<String, Denied> {
        let id = self.runnable_id(raw_id)?;
        if self.is_parked_for_model(&id) {
            return Err(Denied {
                state: "error",
                message: format!(
                    "Extension \"{}\" is waiting for the AI model's answer. Try again when it has come.",
                    self.extension_display_title(&id)
                ),
            });
        }
        Ok(id)
    }

    fn is_parked_for_model(&self, ext_id: &str) -> bool {
        self.ai_calls
            .values()
            .any(|w| w.call.is_wasm && w.call.extension == ext_id)
    }

    /// Takes a call from `result` — what the engine came back with — to its end, to a question
    /// for the user, or to a `brulion.ai` that somebody has to answer ([`Self::answer_model`]).
    fn go_on(&mut self, mut result: CallResult, mut call: OpenCall) -> CallStep {
        loop {
            self.count_answer(&mut call);
            if let CallOrigin::Reaction { hook, .. } = &call.origin
                && result.status == Status::Suspended
                && result.value.get("kind").to_qstring() != "ai"
            {
                self.cancel_engine_call(call.is_wasm, result.call);
                result = CallResult {
                    status: Status::Error,
                    value: Variant::Null,
                    error: format!(
                        "brulion.on(\"{}\"): a hook cannot ask a question",
                        hook.event
                    ),
                    call: 0,
                };
                break;
            }
            result = self.resolve_or_suspend(result, &mut call.answers, call.is_wasm);
            if result.status != Status::Suspended || result.value.get("kind").to_qstring() != "ai" {
                break;
            }
            call.ai_rounds = call.ai_rounds.saturating_add(1);
            if call.ai_rounds > MAX_AI_ROUNDS {
                // (Not an error the script could catch and go on asking after.)
                self.cancel_engine_call(call.is_wasm, result.call);
                result = CallResult {
                    status: Status::Error,
                    value: Variant::Null,
                    error: format!("brulion.ai: asked more than {MAX_AI_ROUNDS} times in one call"),
                    call: 0,
                };
                break;
            }
            match self.model_request(&result, &call) {
                Ok(request) => {
                    call.done.absorb(&self.capture.borrow());
                    self.park(&call.extension, call.is_wasm, result.call);
                    let id = AI_CALL_SEQ.fetch_add(1, Ordering::Relaxed);
                    let (alive, call_gone) = oneshot::channel();
                    let ticket = Box::new(AiTicket {
                        id,
                        extension: call.extension.clone(),
                        is_reaction: matches!(call.origin, CallOrigin::Reaction { .. }),
                        request,
                        mutated_paths: call.done.mutated_paths.clone(),
                        call_gone,
                    });
                    let origin = call.origin.clone();
                    self.ai_calls.insert(
                        id,
                        AiCall {
                            engine_call: result.call,
                            call,
                            _alive: alive,
                        },
                    );
                    return CallStep::Model { ticket, origin };
                }
                // Refused before anything is sent: the script gets the error at its line.
                Err(why) => {
                    result = self.resume_engine_call(
                        call.is_wasm,
                        result.call,
                        &Variant::Map(refusal(&why)),
                    );
                }
            }
        }
        call.done.absorb(&self.capture.borrow());
        if result.status == Status::Suspended {
            self.park(&call.extension, call.is_wasm, result.call);
        }
        let seen = self.seen.take();
        CallStep::Done(match call.origin.clone() {
            CallOrigin::Action { view_id } => {
                CallDone::Action(Box::new(self.finish_action(&result, call, view_id)))
            }
            CallOrigin::Command => CallDone::Command(Box::new(self.finish_command(result, call))),
            CallOrigin::Reaction { hook, .. } => {
                self.finish_reaction(&result, &hook, seen.encrypted_day);
                if result.ok()
                    && !call.done.app_actions.is_empty()
                    && let Some(host) = self
                        .host_bridge
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone()
                {
                    let actions = std::mem::take(&mut call.done.app_actions);
                    if let Err(err) = host.apply_app_actions(actions) {
                        log::warn!(
                            "extension {}: brulion.app action failed: {err}",
                            hook.extension
                        );
                    }
                }
                // (A message nobody asked for says whose it is.)
                let title = one_line_label(
                    &self.extension_display_title(&hook.extension),
                    &hook.extension,
                );
                let notices = call.done.notices.iter();
                CallDone::Reaction(ReactionDone {
                    mutated_paths: call.done.mutated_paths,
                    notices: notices.map(|n| format!("{title}: {n}")).collect(),
                    #[cfg(test)]
                    notifications: call.done.notifications,
                })
            }
        })
    }

    /// The request of a call that stopped at `brulion.ai` — checked, limited, and only from an
    /// extension that may ask a model.
    fn model_request(
        &self,
        result: &CallResult,
        call: &OpenCall,
    ) -> Result<brulion_ai::Request, String> {
        // (The engines refuse the call without the permission; this is the second lock.)
        let permitted = self
            .loaded
            .get(&call.extension)
            .is_some_and(|record| record.permissions.iter().any(|p| p == "ai"));
        if !permitted {
            return Err("permission denied: ai".to_owned());
        }
        let waiting = self
            .ai_calls
            .values()
            .filter(|w| w.call.extension == call.extension)
            .count();
        if waiting >= MAX_AI_WAITING {
            return Err(format!(
                "{MAX_AI_WAITING} requests are already waiting for an answer"
            ));
        }
        let request = brulion_ai::request_from(&result.value.get("request").to_map(), None)?;
        if matches!(call.origin, CallOrigin::Reaction { .. }) {
            let mut so_far = self.reaction_writes.borrow_mut();
            so_far.ask(&call.extension, Instant::now())?;
        }
        Ok(request)
    }

    fn finish_action(
        &mut self,
        result: &CallResult,
        call: OpenCall,
        view_id: String,
    ) -> ExtActionResultDto {
        let ext_id = call.extension.as_str();
        let feedback = extract_action_feedback(result);
        let question = self.build_suspended_question(result, &call);
        let open_page = feedback.open_page.or(call.done.open_page);
        let action_error = if result.ok() || question.is_some() {
            None
        } else if result.error.is_empty() {
            Some(format!("Action failed: {}", result.status.name()))
        } else {
            Some(result.error.clone())
        };

        // Re-render freshly using cached params for this view so UI reflects new vault & VM state.
        // For a suspended WASM call, reuse the last rendered view rather than re-entering a
        // parked `wasmi` store while its `TypedResumableCall` is alive.
        let mut rendered = if question.is_some() && call.is_wasm {
            self.last_rendered_view(ext_id, &view_id)
        } else {
            let cached_params = self
                .last_view_params
                .get(&(ext_id.to_owned(), view_id.clone()))
                .map(variant_map_to_serde_json);
            self.render_view(ext_id, Some(&view_id), cached_params.as_ref())
        };
        let mut logs = call.done.logs;
        logs.append(&mut rendered.logs);
        rendered.logs = logs;

        let app_actions = if action_error.is_none() && question.is_none() {
            call.done.app_actions
        } else {
            Vec::new()
        };
        ExtActionResultDto {
            ok: action_error.is_none(),
            view: rendered,
            toast: feedback.toast,
            toast_tone: feedback.toast_tone,
            mutated_paths: call.done.mutated_paths,
            open_page,
            question,
            error: action_error,
            app_actions,
        }
    }

    /// The view as it was drawn last, or an empty one.
    fn last_rendered_view(&self, ext_id: &str, view_id: &str) -> ExtViewResultDto {
        self.last_rendered_views
            .get(&(ext_id.to_owned(), view_id.to_owned()))
            .cloned()
            .unwrap_or_else(|| ExtViewResultDto {
                extension_id: ext_id.to_owned(),
                view_id: view_id.to_owned(),
                title: self.extension_display_title(ext_id),
                root: ExtNodeDto::Stack {
                    children: Vec::new(),
                },
                logs: Vec::new(),
                elapsed_ms: 0,
                timer: None,
                error: None,
            })
    }

    fn finish_command(&mut self, result: CallResult, call: OpenCall) -> ExtCommandResultDto {
        let feedback = extract_action_feedback(&result);
        let question = self.build_suspended_question(&result, &call);
        let result_ok = result.ok();
        let ok = result_ok || question.is_some();
        let (output, value) = if result_ok {
            (
                format_variant_output(&result.value),
                variant_to_serde_json(&result.value),
            )
        } else {
            (String::new(), JsonValue::Null)
        };
        let error = if ok {
            None
        } else if result.error.is_empty() {
            Some(format!("Command failed: {}", result.status.name()))
        } else {
            Some(result.error)
        };
        let app_actions = if result_ok && question.is_none() {
            call.done.app_actions
        } else {
            Vec::new()
        };
        ExtCommandResultDto {
            ok,
            output,
            value,
            logs: call.done.logs,
            toast: feedback.toast,
            toast_tone: feedback.toast_tone,
            open_page: feedback.open_page.or(call.done.open_page),
            mutated_paths: call.done.mutated_paths,
            elapsed_ms: elapsed_ms_since(call.started),
            question,
            error,
            app_actions,
        }
    }

    // ---- reactions (`brulion.on`) ------------------------------------------------------------

    fn notebook(&self) -> VmNotebook {
        VmNotebook {
            root: self.vault_root.clone(),
            device_state: self.device_state.clone(),
        }
    }

    fn is_of(&self, notebook: &VmNotebook) -> bool {
        self.vault_root == normalize_root_str(&notebook.root)
            && self.device_state == notebook.device_state
    }

    fn console_line(&self, kind: &str, text: &str, extension: &str) {
        self.console_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(kind, text, extension);
    }

    /// Keeps the reactions in step with what was done since the last time: which notes changed
    /// and who wrote them (`depth`: how deep in a chain the extensions' writes are), the timers
    /// started, and the functions that react.
    fn settle(&mut self, depth: i64) {
        let steps = self.steps.take();
        let replaced = self.index.borrow_mut().take_replaced();
        self.reactions
            .wrote(&steps, depth, replaced, &self.index.borrow());

        let mut hooks: Vec<Hook> = self.engine.hooks("").into_iter().map(Hook::luau).collect();
        hooks.extend(self.wasm_engine.hooks("").into_iter().map(Hook::wasm));
        for extension in self.feed.take_switched_on() {
            // (A page in place of a built-in one runs, and was stopped, under that one's id.)
            let running =
                |m: &&LoadedExtensionMeta| m.id == extension && m.state == RunState::Running;
            match self.meta.iter().find(running) {
                Some(m) => {
                    let id = m.runs_as.clone().unwrap_or(extension);
                    self.let_react_again(&id);
                }
                // (It has yet to be loaded.)
                None => self.feed.switched_on(&extension),
            }
        }
        hooks.retain(|h| !self.stopped.contains_key(&h.extension));
        self.reactions.set_hooks(hooks);
        self.index
            .borrow_mut()
            .record_replaced(self.reactions.follows_notes());

        self.apply_timer_calls();
    }

    fn current_host_bridge(&self) -> Option<Arc<dyn AppHostBridge>> {
        self.host_bridge
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn emit_timers_state(&self, ended: Vec<ExtTimerEndedDto>) {
        if let Some(host) = self.current_host_bridge() {
            let now_ms = (self.wall_now_ms.borrow())();
            let timers = self
                .timers
                .active_dtos(now_ms, |id| self.extension_display_title(id));
            host.emit_timers_update(&ExtTimersEventDto { timers, ended });
        }
    }

    fn apply_timer_calls(&mut self) -> bool {
        let calls = self.timer_calls.take();
        if calls.is_empty() {
            return false;
        }
        let now_ms = (self.wall_now_ms.borrow())();
        let vault_id = self.vault.borrow().id().to_owned();
        let locale = self.locale.clone();
        let host = self.current_host_bridge();
        let mut changed = false;
        for (extension, timer) in calls {
            let ext_title = self.extension_display_title(&extension);
            match timer {
                Some(spec) => {
                    let running =
                        self.timers
                            .start(&extension, DEFAULT_TIMER_ID, &ext_title, spec, now_ms);
                    let armed = if let Some(host) = host.as_ref() {
                        let req = build_arm_request(
                            &extension,
                            DEFAULT_TIMER_ID,
                            &ext_title,
                            &running,
                            &vault_id,
                            &locale,
                        );
                        host.arm_platform_timer(&req)
                    } else {
                        false
                    };
                    self.timers.set_native_armed(
                        &extension,
                        DEFAULT_TIMER_ID,
                        running.end_ms,
                        armed,
                    );
                    changed = true;
                }
                None => {
                    let removed = self.timers.stop(&extension, None);
                    if !removed.is_empty() {
                        if let Some(host) = host.as_ref() {
                            for (ext_id, tid) in &removed {
                                host.cancel_platform_timer(&timer_notification_id(
                                    &vault_id, ext_id, tid,
                                ));
                            }
                        }
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.keep_timers();
            self.emit_timers_state(Vec::new());
        }
        changed
    }

    fn list_timers_dto(&self) -> ExtTimersEventDto {
        let now_ms = (self.wall_now_ms.borrow())();
        ExtTimersEventDto {
            timers: self
                .timers
                .active_dtos(now_ms, |id| self.extension_display_title(id)),
            ended: Vec::new(),
        }
    }

    fn stop_timer_by_id(&mut self, id: &str) -> ExtTimersEventDto {
        if let Some((ext_id, tid)) = self.timers.stop_by_id(id) {
            let vault_id = self.vault.borrow().id().to_owned();
            if let Some(host) = self.current_host_bridge() {
                host.cancel_platform_timer(&timer_notification_id(&vault_id, &ext_id, &tid));
            }
            self.keep_timers();
            self.emit_timers_state(Vec::new());
        }
        self.list_timers_dto()
    }

    /// The user switched `extension` on: its reactions run again, and count from nothing.
    fn let_react_again(&mut self, extension: &str) {
        self.reaction_writes.borrow_mut().of.remove(extension);
        self.reactions.begin_anew(extension);
        if self.stopped.remove(extension).is_some() {
            self.keep_stopped();
        }
    }

    /// A reaction to what came from outside made a page, before or after it waited for the model:
    /// one answer to the outside, however many pages it makes.
    fn count_answer(&mut self, call: &mut OpenCall) {
        if let CallOrigin::Reaction { outside, .. } = &mut call.origin
            && *outside
            && self.reaction_writes.borrow().made
        {
            *outside = false;
            if self.reactions.answered(&call.extension, (self.now)()) {
                let over = (call.extension.clone(), Stopped::Answers);
                self.reaction_writes.borrow_mut().over.push(over);
            }
        }
    }

    /// Stops the reactions of the extensions that came to the end of what they may.
    fn stop_reactions(&mut self) {
        let over = std::mem::take(&mut self.reaction_writes.borrow_mut().over);
        for (id, why) in over {
            if self.stopped.contains_key(&id) {
                continue;
            }
            self.stopped.insert(id.clone(), why.name().to_owned());
            self.keep_stopped();
            let title = one_line_label(&self.extension_display_title(&id), &id);
            let line = stopped(&title, why);
            log::warn!("extension {id}: its reactions are off: {}", why.name());
            self.console_line("error", &line, &id);
            self.untold.push(line);
        }
    }

    fn keep_stopped(&mut self) {
        let mut kept = StoreObject::new();
        for (id, why) in &self.stopped {
            kept.insert(id.as_str(), why.as_str());
        }
        let mut vault = self.vault.borrow_mut();
        if kept.is_empty() {
            vault.store().remove(STOPPED_KEY);
        } else {
            vault.store().set(STOPPED_KEY, StoreValue::Object(kept));
        }
    }

    fn keep_timers(&mut self) {
        let mut vault = self.vault.borrow_mut();
        match self.timers.to_store() {
            Some(kept) => vault.store().set(TIMERS_KEY, kept),
            None => {
                vault.store().remove(TIMERS_KEY);
            }
        }
    }

    fn reacts(&self, extension: &str, event: &str) -> bool {
        self.reactions
            .hooks()
            .iter()
            .any(|h| h.extension == extension && h.event == event)
    }

    /// The extensions whose reactions wait: the model has yet to answer one of them, and they
    /// are called in turn; or a call of the plugin waits — for the user, for the model —, and it
    /// can be in one at a time.
    fn held(&self) -> HashSet<String> {
        let mut held: HashSet<String> = self
            .suspended_meta
            .iter()
            .filter(|((_, is_wasm), _)| *is_wasm)
            .map(|(_, (id, _))| id.clone())
            .collect();
        held.extend(self.wasm_engine.waiting_plugins());
        held.extend(
            self.ai_calls
                .values()
                .filter(|w| matches!(w.call.origin, CallOrigin::Reaction { .. }))
                .map(|w| w.call.extension.clone()),
        );
        held
    }

    /// What the app needs to know to have the reactions run at the right time.
    fn report(&self) -> VmReport {
        let hooks = self.reactions.hooks();
        let held = self.held();
        VmReport {
            notebook: Some(self.notebook()),
            loaded: self.switches_known,
            events: hooks.iter().map(|h| h.event.clone()).collect(),
            extensions: self
                .meta
                .iter()
                .filter(|m| m.live.is_none() && m.state == RunState::Running)
                .map(|m| m.id.clone())
                .collect(),
            burst: self.reactions.has_burst(),
            untold: self.reactions.has_found(),
            turns: self.reactions.has_turn(|h| held.contains(&h.extension)),
            timer_ms: self.timers.next_end(|_| true),
            builtin_timer_ms: self.timers.next_end(is_builtin_id),
        }
    }

    /// Follows the files at `paths` alone; `true` when one of the notes changed.
    fn sync_paths(&mut self, paths: &BTreeSet<String>) -> bool {
        let mut vault = self.vault.borrow_mut();
        for path in paths {
            let absolute = vault.absolute_path(path);
            vault.on_watcher_event(&absolute, false);
        }
        vault.process_pending_events();
        let mut touched = paths.clone();
        for event in vault.take_events() {
            if let VaultEvent::Changed { changes, .. } = event {
                for change in changes {
                    touched.insert(change.path);
                    touched.insert(change.old_path);
                }
            }
        }
        let mut index = self.index.borrow_mut();
        let before = index.version();
        index.begin_batch(Links::AtEnd);
        for path in &touched {
            if path.is_empty()
                || vault_paths::is_ignored(path)
                || vault_paths::is_conflict_copy(path)
            {
                continue;
            }
            match vault.stat(path) {
                Some(found) if found.is_dir => {}
                Some(_) => index_file(&mut vault, &mut index, path),
                None => index.remove(path),
            }
        }
        index.end_batch(Links::AtEnd);
        index.version() != before
    }

    /// Runs the reactions to `news`, for a slice of time: what is left waits for the next round
    /// ([`VmReport::turns`]). `switches`: which extensions are on now.
    fn react(&mut self, switches: Vec<(String, bool)>, news: News) -> ReactionRound {
        self.reload_device_state();
        if news.timers_only {
            // Restricted Mode is active right now: silently drop expired notebook-extension timers
            // and cancel their alarms, while delivering and hooking ONLY built-in timers.
            self.sync_from_disk();
            let mut enabled_map = self.enabled_map.clone();
            enabled_map.extend(switches);
            self.follow_loaded(Some(&enabled_map), false);
            self.reactions.drop_waiting();
            let dropped = self.drop_expired_timers(|id| !is_builtin_id(id));
            let ended = self.take_ended_timers(is_builtin_id, news.opened_ms);
            let ended_dtos = self.deliver_ended_timers(&ended);
            let mut round = ReactionRound::default();
            #[cfg(test)]
            {
                round.ended_timers = ended_dtos.clone();
            }
            if !dropped.is_empty() || !ended.is_empty() {
                self.emit_timers_state(ended_dtos);
            }
            self.raise_timers(&ended);
            let until = Instant::now() + REACTIONS_SLICE;
            while Instant::now() < until {
                if self.current_host_bridge().is_some_and(|h| h.is_locked()) {
                    break;
                }
                let held = self.held();
                let Some(turn) = self
                    .reactions
                    .next(|h| held.contains(&h.extension) || !is_builtin_id(&h.extension))
                else {
                    break;
                };
                let step = self.run_reaction(turn);
                round.add(step);
            }
            round.notices.append(&mut self.untold);
            return round;
        }
        if news.drop_waiting {
            self.sync_from_disk();
            self.settle(1);
            self.reactions.drop_waiting();
            // (Nor is the end of a notebook-extension timer that ran out meanwhile told of.)
            let dropped = self.drop_expired_timers(|id| !is_builtin_id(id));
            if !dropped.is_empty() {
                self.emit_timers_state(Vec::new());
            }
        }
        // Every note that changed is read before a reaction reads it, also of a burst that goes on:
        // what it makes of an old text it would write over the new one. And so are the pages of the
        // extensions themselves.
        let changed = if news.read_all || news.rest.is_some() {
            self.sync_from_disk()
        } else {
            let paths = news.named.keys().chain(&news.saved).chain(&news.pending);
            let pages = self.meta.iter().filter_map(|m| own_page(&m.id));
            let paths = paths.cloned().chain(pages.map(str::to_owned)).collect();
            self.sync_paths(&paths)
        };
        let mut enabled_map = self.enabled_map.clone();
        enabled_map.extend(switches);
        // (What was switched off, changed or is no longer approved is unloaded here.)
        self.follow_loaded(Some(&enabled_map), changed);
        let others = news.rest.or(news.untold.then_some(Origin::Other));
        let mut named = news.named;
        if others.is_some() {
            for path in self.feed.written_by_app() {
                named.insert(path, Origin::App);
            }
        }
        self.reactions.told(&named, others, &self.index.borrow());

        if news.opened {
            let today = self.today();
            let arg = VariantMap::from([("date".to_owned(), vtext(today))]);
            self.reactions.raise("open", &arg, None);
        }
        let ended = self.take_ended_timers(|_| true, news.opened_ms);
        let ended_dtos = self.deliver_ended_timers(&ended);
        let mut round = ReactionRound::default();
        #[cfg(test)]
        {
            round.ended_timers = ended_dtos.clone();
        }
        if !ended.is_empty() {
            self.emit_timers_state(ended_dtos);
        }
        self.raise_timers(&ended);
        if let Some((day, previous)) = news.day {
            let arg = VariantMap::from([
                ("date".to_owned(), vtext(day.to_string())),
                ("previous".to_owned(), vtext(previous.to_string())),
            ]);
            self.reactions.raise("day", &arg, None);
        }
        for path in &news.saved {
            self.reactions.raise("save", &page_event(path), None);
        }
        if let Some((route, previous)) = &news.route {
            let arg = Self::route_event(route, previous);
            self.reactions.raise("route", &arg, None);
        }
        if news.settled {
            self.reactions.flush();
        }
        self.tell_left_out();

        let notebook = self.notebook();
        let until = Instant::now() + REACTIONS_SLICE;
        while Instant::now() < until && self.feed.may_go_on(&notebook) {
            let held = self.held();
            let Some(turn) = self.reactions.next(|h| held.contains(&h.extension)) else {
                break;
            };
            let step = self.run_reaction(turn);
            round.add(step);
        }
        round.notices.append(&mut self.untold);
        round
    }

    fn today(&self) -> String {
        self.index
            .borrow()
            .time_zone()
            .to_datetime(jiff::Timestamp::now())
            .date()
            .to_string()
    }

    fn drop_expired_timers(&mut self, predicate: impl Fn(&str) -> bool) -> Vec<(String, String)> {
        let now_ms = (self.wall_now_ms.borrow())();
        let dropped = self.timers.drop_expired(now_ms, predicate);
        if !dropped.is_empty() {
            let vault_id = self.vault.borrow().id().to_owned();
            if let Some(host) = self.current_host_bridge() {
                for (ext_id, tid) in &dropped {
                    host.cancel_platform_timer(&timer_notification_id(&vault_id, ext_id, tid));
                }
            }
            self.keep_timers();
        }
        dropped
    }

    /// Removes and returns expired timers matching `predicate`, persisting immediately so each
    /// timer fires at most once even across restarts.
    fn take_ended_timers(
        &mut self,
        predicate: impl Fn(&str) -> bool,
        opened_ms: i64,
    ) -> Vec<EndedExtensionTimer> {
        let now_ms = (self.wall_now_ms.borrow())();
        let vault_id = self.vault.borrow().id().to_owned();
        let locale = self.locale.clone();
        let titles = self.ext_titles.borrow().clone();
        let ended =
            self.timers
                .take_ended(now_ms, opened_ms, &vault_id, &locale, predicate, |id| {
                    titles
                        .get(id)
                        .filter(|s| !s.trim().is_empty())
                        .cloned()
                        .unwrap_or_else(|| {
                            let builtin = builtin_name(id, &locale);
                            if !builtin.trim().is_empty() {
                                builtin
                            } else {
                                id.to_owned()
                            }
                        })
                });
        if !ended.is_empty() {
            self.keep_timers();
        }
        ended
    }

    fn is_timer_extension_runnable(&self, ext_id: &str) -> bool {
        self.loaded.contains_key(ext_id)
            || (is_builtin_id(ext_id) && builtin_enabled(&self.enabled_map, ext_id))
    }

    fn deliver_ended_timers(&self, ended: &[EndedExtensionTimer]) -> Vec<ExtTimerEndedDto> {
        let host = self.current_host_bridge();
        let mut dtos = Vec::new();
        for timer in ended {
            if !self.is_timer_extension_runnable(&timer.extension_id) {
                if let Some(host) = host.as_ref() {
                    host.cancel_platform_timer(&timer.notification_id);
                }
                continue;
            }
            if let Some(host) = host.as_ref() {
                host.deliver_timer_ended(timer);
            }
            dtos.push(timer.to_dto());
        }
        dtos
    }

    /// Dispatches `"timer"` hooks for runnable extensions whose timers just ended.
    fn raise_timers(&mut self, ended: &[EndedExtensionTimer]) {
        for timer in ended {
            if !self.is_timer_extension_runnable(&timer.extension_id) {
                continue;
            }
            if !self.reacts(&timer.extension_id, "timer") {
                continue;
            }
            let arg = VariantMap::from([
                ("label".to_owned(), vtext(&timer.spec.label)),
                ("seconds".to_owned(), Variant::Int(timer.spec.seconds)),
                ("late".to_owned(), Variant::Bool(timer.late)),
            ]);
            self.reactions
                .raise("timer", &arg, Some(&timer.extension_id));
        }
    }

    fn route_event(route: &WindowRoute, previous: &str) -> VariantMap {
        let mut event = VariantMap::from([
            ("view".to_owned(), vtext(&route.view)),
            ("previous".to_owned(), vtext(previous)),
        ]);
        if !route.path.is_empty() {
            event.insert("path".into(), vtext(&route.path));
        }
        if route.view == "page" {
            event.insert("page".into(), vtext(note_display_title(&route.path)));
        }
        if !route.date.is_empty() {
            event.insert("date".into(), vtext(&route.date));
        }
        if !route.extension.is_empty() {
            event.insert("extension".into(), vtext(&route.extension));
            event.insert("name".into(), vtext(&route.name));
        }
        event
    }

    /// Says in the console what of a burst reached no reaction.
    fn tell_left_out(&mut self) {
        let left_out = self.reactions.take_left_out();
        if left_out.too_deep > 0 {
            self.console_line(
                "info",
                &chain_stopped(ChangeBatch::MAX_DEPTH, left_out.too_deep),
                "",
            );
        }
        if left_out.returned > 0 {
            self.console_line(
                "info",
                &written_in_turns(Reactions::MAX_RETURNS, left_out.returned),
                "",
            );
        }
        if left_out.too_many > 0 {
            self.console_line(
                "info",
                &too_many_at_once(Reactions::MAX_WAITING, left_out.too_many),
                "",
            );
        }
    }

    fn run_reaction(&mut self, turn: Turn) -> CallStep {
        self.begin_call();
        let Turn {
            hook,
            event,
            depth,
            outside,
        } = turn;
        {
            let mut writes = self.reaction_writes.borrow_mut();
            (writes.counting, writes.made) = (true, false);
        }
        let result = match hook.luau {
            Some(id) => self.engine.run_hook(id, &event),
            None => self
                .wasm_engine
                .run_hook(&hook.extension, &hook.event, &event),
        };
        let call = OpenCall {
            extension: hook.extension.clone(),
            is_wasm: hook.luau.is_none(),
            origin: CallOrigin::Reaction {
                hook,
                depth,
                outside,
            },
            started: Instant::now(),
            answers: GivenAnswers::default(),
            done: CallCapture::default(),
            ai_rounds: 0,
        };
        let depth = call.depth_of_writes();
        let step = self.go_on(result, call);
        self.reaction_writes.borrow_mut().counting = false;
        self.stop_reactions();
        self.settle(depth);
        step
    }

    /// A reaction ended: what it returned, or why it failed, goes to the console, and one that
    /// failed for the third time in a row is taken off.
    /// `refused`: what the call was told of a day whose page is encrypted.
    fn finish_reaction(&mut self, result: &CallResult, hook: &Hook, refused: Option<String>) {
        if result.status == Status::NotFound {
            return;
        }
        let id = hook.extension.as_str();
        if !result.ok() {
            let error = if result.error.is_empty() {
                result.status.name()
            } else {
                &result.error
            };
            // (The text is the script's and may quote a note: the console has it, a file has not.)
            log::warn!(
                "extension {id}, reaction to \"{}\": {}",
                hook.event,
                result.status.name()
            );
            self.console_line("error", error, id);
        } else if !matches!(result.value, Variant::Null) {
            self.console_line("result", &format_variant_output(&result.value), id);
        }
        // (No fault of the hook: the user encrypted the day, and tomorrow's page may be plain.)
        if !result.ok() && refused.is_some_and(|refusal| result.error.contains(&refusal)) {
            return;
        }
        if self.reactions.ended(hook, result.ok()) {
            if let Some(number) = hook.luau {
                self.engine.remove_hook(number);
            }
            let line = taken_off(&self.extension_display_title(id), &hook.event);
            log::warn!("extension {id}: {line}");
            self.console_line("error", &line, id);
        }
    }

    fn eval_console(&mut self, code: &str, extension_id: Option<&str>) -> ExtConsoleResultDto {
        let started = Instant::now();
        self.begin_call();

        // The console's own environment needs no extension; one named by the caller must be
        // switched on, approved and written in Luau.
        let requested = extension_id
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != CONSOLE_EXT_ID);
        let resolved = match requested {
            None => Ok(CONSOLE_EXT_ID.to_owned()),
            Some(raw) => self.runnable_id(raw).map_err(|denied| denied.message),
        }
        .and_then(|id| {
            if self.engine.is_loaded(&id) {
                Ok(id)
            } else {
                Err(format!("Extension \"{id}\" is not loaded in the Luau VM."))
            }
        });
        let target = match resolved {
            Ok(id) => id,
            Err(message) => {
                return ExtConsoleResultDto {
                    ok: false,
                    status: Status::NotFound.name().to_owned(),
                    output: String::new(),
                    value: JsonValue::Null,
                    logs: Vec::new(),
                    elapsed_ms: elapsed_ms_since(started),
                    mutated_paths: Vec::new(),
                    error: Some(message),
                    app_actions: Vec::new(),
                };
            }
        };
        let target = target.as_str();

        self.engine.set_limits(CONSOLE_VM_LIMITS);
        let mut result = self.engine.evaluate(target, code, "console");
        if result.status == Status::Suspended {
            self.engine.cancel_call(result.call);
            result = CallResult {
                status: Status::Error,
                value: Variant::Null,
                error:
                    "Interactive prompts (ask/choose/form) are not supported inside console eval."
                        .to_owned(),
                call: 0,
            };
        }
        self.engine.set_limits(DEFAULT_VM_LIMITS);

        let (logs, mutated_paths, app_actions) = {
            let cap = self.capture.borrow();
            (
                cap.logs.clone(),
                cap.mutated_paths.clone(),
                if result.ok() {
                    cap.app_actions.clone()
                } else {
                    Vec::new()
                },
            )
        };

        let ok = result.ok();
        let value = variant_to_serde_json(&result.value);
        let output = if ok {
            format_variant_output(&result.value)
        } else {
            String::new()
        };
        let error = if ok {
            None
        } else if result.error.is_empty() {
            Some(format!("Evaluation failed: {}", result.status.name()))
        } else {
            Some(result.error)
        };
        if let Some(err_msg) = &error {
            let src = if target == CONSOLE_EXT_ID {
                "console"
            } else {
                target
            };
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("error", err_msg, src);
        }

        ExtConsoleResultDto {
            ok,
            status: result.status.name().to_owned(),
            output,
            value,
            logs,
            elapsed_ms: elapsed_ms_since(started),
            mutated_paths,
            error,
            app_actions,
        }
    }

    fn sync_live_registry(&self) {
        let mut reg = self.live_registry.lock().unwrap_or_else(|e| e.into_inner());
        reg.extensions.clear();
        for (id, spec) in &self.live_overrides {
            reg.extensions.insert(id.clone(), spec.to_info());
        }
        reg.contributions.clear();
        for c in self.engine.contributions("") {
            if let Some(meta) = self
                .meta
                .iter()
                .find(|m| m.live.is_some() && m.id == c.extension)
            {
                reg.contributions
                    .push(luau_contribution_to_dto(&c.extension, &meta.name, &c));
            }
        }
        reg.running_ids = self
            .meta
            .iter()
            .filter(|m| m.live.is_some())
            .map(|m| m.id.clone())
            .collect();
    }

    /// The id code loaded as `live_id` runs under: the one of the page or built-in it shadows
    /// ([`LoadedExtensionMeta::is_named`]), else its own.
    fn live_run_id(&self, live_id: &str) -> String {
        self.meta
            .iter()
            .find(|m| m.is_named(live_id))
            .map_or_else(|| live_id.to_owned(), |m| m.id.clone())
    }

    fn load_live_extension(&mut self, spec: LiveExtensionSnapshot, dark: bool) -> LiveLoadOutcome {
        let clean_id = spec.id.trim().to_owned();
        let effective_title = if spec.title.trim().is_empty() {
            clean_id.clone()
        } else {
            spec.title.trim().to_owned()
        };
        let run_id = self.live_run_id(&clean_id);
        let replaced = self.live_overrides.contains_key(&clean_id)
            || self.meta.iter().any(|m| m.is_named(&clean_id));
        let prev_live = self.live_overrides.get(&clean_id).cloned();

        let ext = Extension::new(run_id.clone(), spec.source.clone())
            .permissions(spec.permissions.clone())
            .named(effective_title.clone());
        self.begin_call();
        // The calls of the code it takes the place of are over.
        let waiting: Vec<u64> = self
            .ai_calls
            .iter()
            .filter(|(_, waiting)| waiting.call.extension == run_id)
            .map(|(ticket, _)| *ticket)
            .collect();
        for ticket in waiting {
            self.give_up_model(ticket);
        }
        let res = self.engine.load(&ext);

        if !res.ok() {
            let err_msg = if res.error.is_empty() {
                format!("{effective_title}: load failed ({})", res.status.name())
            } else {
                res.error
            };
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("error", &err_msg, &clean_id);
            // Restore any previous working version so failed code is never kept.
            if let Some(prev) = &prev_live {
                let prev_ext = Extension::new(run_id, prev.source.clone())
                    .permissions(prev.permissions.clone())
                    .named(prev.title.clone());
                let _ = self.engine.load(&prev_ext);
            } else {
                self.loaded.remove(&run_id);
                self.failed.remove(&run_id);
                self.inputs = None;
                self.refresh_extensions(true);
            }
            let dto = LiveLoadResultDto {
                ok: false,
                id: clean_id,
                title: effective_title,
                replaced: false,
                commands: Vec::new(),
                views: Vec::new(),
                hooks: Vec::new(),
                contributions: 0,
                permissions: spec.permissions,
                theme: None,
                input_rules: None,
                tag_styles: None,
                replaced_views: None,
                line: parse_luau_error_line(&err_msg),
                error: Some(err_msg),
            };
            return LiveLoadOutcome {
                result: dto,
                previous: None,
                overlay: self.collect_host_overlay(dark),
            };
        }
        // (It has no switch: to load it is to switch it on.)
        self.let_react_again(&run_id);

        // Shadow any built-in WASM plugin of the same id while this live extension is loaded.
        self.wasm_engine.unload(&run_id);
        let key = live_key(&spec.source, &spec.permissions);
        let who = if spec.who.trim().is_empty() {
            "agent".to_owned()
        } else {
            spec.who.trim().to_owned()
        };
        self.live_overrides.insert(
            clean_id.clone(),
            LiveOverride {
                id: clean_id.clone(),
                title: effective_title.clone(),
                source: spec.source,
                permissions: spec.permissions.clone(),
                who,
            },
        );
        self.failed.remove(&run_id);
        self.loaded.insert(
            run_id.clone(),
            LoadedRecord {
                key,
                permissions: spec.permissions.clone(),
                error: None,
            },
        );
        self.inputs = None;
        self.refresh_extensions(true);
        self.sync_live_registry();

        let commands: Vec<String> = self
            .engine
            .commands()
            .into_iter()
            .filter(|c| c.extension == run_id)
            .map(|c| c.name)
            .collect();
        let views: Vec<String> = self
            .engine
            .views()
            .into_iter()
            .filter(|v| v.extension == run_id)
            .map(|v| v.name)
            .collect();
        let hooks: Vec<String> = self
            .engine
            .hooks("")
            .into_iter()
            .filter(|h| h.extension == run_id)
            .map(|h| h.event)
            .collect();
        let contributions = self
            .engine
            .contributions("")
            .into_iter()
            .filter(|c| c.extension == run_id)
            .count();
        let has_theme = self.engine.themes().iter().any(|t| t.extension == run_id);
        let input_rules = self
            .engine
            .input_rules()
            .into_iter()
            .filter(|r| r.extension == run_id)
            .count();
        let tag_styles = self
            .engine
            .tag_styles()
            .into_iter()
            .filter(|s| s.extension == run_id)
            .count();
        let replaced_views: Vec<String> = self
            .engine
            .view_replacements()
            .into_iter()
            .filter(|r| r.extension == run_id)
            .map(|r| r.builtin)
            .collect();

        let dto = LiveLoadResultDto {
            ok: true,
            id: clean_id,
            title: effective_title,
            replaced,
            commands,
            views,
            hooks,
            contributions,
            permissions: spec.permissions,
            theme: has_theme.then_some(true),
            input_rules: (input_rules > 0).then_some(input_rules),
            tag_styles: (tag_styles > 0).then_some(tag_styles),
            replaced_views: (!replaced_views.is_empty()).then_some(replaced_views),
            error: None,
            line: None,
        };
        LiveLoadOutcome {
            result: dto,
            previous: prev_live.map(|p| p.to_snapshot()),
            overlay: self.collect_host_overlay(dark),
        }
    }

    fn unload_live_extension(
        &mut self,
        id: &str,
        dark: bool,
    ) -> (LiveUnloadResultDto, ExtensionAppOverlayDto) {
        // By the id it was loaded with, or by the one it runs under in the lists.
        let named = id.trim();
        let clean_id = self
            .meta
            .iter()
            .filter(|m| m.id == named)
            .find_map(|m| m.live.as_ref())
            .filter(|_| !self.live_overrides.contains_key(named))
            .map_or_else(|| named.to_owned(), |(live_id, _)| live_id.clone());
        let clean_id = clean_id.as_str();
        let unloaded = self.live_overrides.remove(clean_id).is_some();
        if unloaded {
            self.unload_extension(clean_id);
            self.inputs = None;
            self.refresh_extensions(true);
            self.sync_live_registry();
        }
        let live: Vec<String> = self.live_overrides.keys().cloned().collect();
        (
            LiveUnloadResultDto {
                id: clean_id.to_owned(),
                unloaded,
                live,
            },
            self.collect_host_overlay(dark),
        )
    }

    fn reload_all(
        &mut self,
        enabled_map: Option<&EnabledMap>,
        dark: bool,
    ) -> (LiveReloadResultDto, ExtensionAppOverlayDto) {
        let non_live: Vec<String> = self
            .loaded
            .keys()
            .filter(|id| !self.live_overrides.contains_key(*id))
            .cloned()
            .collect();
        for id in non_live {
            self.unload_extension(&id);
        }
        self.failed
            .retain(|id, _| self.live_overrides.contains_key(id));
        self.inputs = None;
        self.follow(enabled_map);
        self.sync_live_registry();
        let reloaded = self.loaded.len();
        let live: Vec<String> = self.live_overrides.keys().cloned().collect();
        (
            LiveReloadResultDto { reloaded, live },
            self.collect_host_overlay(dark),
        )
    }

    fn extension_display_title(&self, ext_id: &str) -> String {
        if let Some(meta) = self
            .meta
            .iter()
            .find(|m| m.id == ext_id || m.runs_as.as_deref() == Some(ext_id))
            && !meta.name.trim().is_empty()
        {
            return meta.name.clone();
        }
        let builtin = builtin_name(ext_id, &self.locale);
        if !builtin.trim().is_empty() {
            builtin
        } else {
            ext_id.to_owned()
        }
    }

    /// The question a suspended call asks the user; `None` for a call that asks none.
    fn build_suspended_question(
        &mut self,
        result: &CallResult,
        call: &OpenCall,
    ) -> Option<ExtSuspendedQuestionDto> {
        let (ext_id, is_wasm) = (call.extension.as_str(), call.is_wasm);
        if result.status != Status::Suspended {
            return None;
        }
        let kind = result.value.get("kind").to_qstring();
        if !matches!(kind.as_str(), "ask" | "choose" | "form") {
            return None;
        }

        let raw_heading = if kind == "form" {
            let t = result.value.get("title").to_qstring();
            if !t.is_empty() {
                t
            } else {
                result.value.get("prompt").to_qstring()
            }
        } else {
            let p = result.value.get("prompt").to_qstring();
            if !p.is_empty() {
                p
            } else {
                result.value.get("title").to_qstring()
            }
        };
        let (title, details) = match raw_heading.split_once('\n') {
            Some((first, rest)) => (first.trim().to_owned(), rest.trim().to_owned()),
            None => (
                raw_heading.trim().to_owned(),
                result.value.get("details").to_qstring(),
            ),
        };
        let placeholder = result.value.get("placeholder").to_qstring();
        let default_value = ["defaultValue", "default", "value"]
            .into_iter()
            .find_map(|key| {
                let v = result.value.get(key);
                (!v.is_null()).then(|| v.to_qstring())
            })
            .unwrap_or_default();

        let options = if kind == "choose" {
            result
                .value
                .get("options")
                .to_list()
                .iter()
                .map(Variant::to_qstring)
                .collect()
        } else {
            Vec::new()
        };

        let fields = if kind == "form" {
            result
                .value
                .get("fields")
                .to_list()
                .iter()
                .enumerate()
                .map(|(idx, item)| parse_question_field(item, idx))
                .collect()
        } else {
            Vec::new()
        };

        // (The window shows one question at a time: this one takes an older one's place.)
        self.cancel_questions(|_| true);
        self.suspended_meta
            .insert((result.call, is_wasm), (ext_id.to_owned(), call.ai_rounds));

        Some(ExtSuspendedQuestionDto {
            serial: result.call,
            kind,
            extension_id: ext_id.to_owned(),
            extension_title: self.extension_display_title(ext_id),
            title,
            details,
            placeholder,
            default_value,
            options,
            fields,
            is_wasm,
        })
    }

    /// Answers what the caller answered beforehand (`given`); comes back with the call ended, or
    /// suspended on a question for the user or on `brulion.ai`.
    fn resolve_or_suspend(
        &self,
        mut result: CallResult,
        given: &mut GivenAnswers,
        is_wasm: bool,
    ) -> CallResult {
        let resume = |call: i64, ans: &Variant| self.resume_engine_call(is_wasm, call, ans);
        let args = &given.args;
        let mut steps = 0;
        while result.status == Status::Suspended && steps < 4 {
            steps += 1;
            let kind = result.value.get("kind").to_qstring();
            if kind == "choose" {
                let options = result.value.get("options").to_list();
                let explicit = (!given.choice_used)
                    .then(|| {
                        args.get("choice")
                            .or_else(|| args.get("plan"))
                            .or_else(|| args.get("answer"))
                            .map(Variant::to_qstring)
                            .filter(|s| !s.is_empty())
                    })
                    .flatten();
                if let Some(choice) = explicit {
                    given.choice_used = true;
                    result = resume(result.call, &vtext(choice));
                    continue;
                }
                if options.len() == 1 {
                    result = resume(result.call, &options[0]);
                    continue;
                }
                // Keep the suspended call alive so the UI can present the choice modal.
                return result;
            }
            if kind == "ask" {
                if !given.ask_used
                    && let Some(answer) = args.get("answer").or_else(|| args.get("value"))
                    && !answer.is_null()
                {
                    given.ask_used = true;
                    result = resume(result.call, answer);
                    continue;
                }
                // Keep the suspended call alive so the UI can present the text prompt modal.
                return result;
            }
            if kind == "form" {
                if !given.form_used
                    && let Some(answer @ Variant::Map(_)) = args.get("form")
                {
                    given.form_used = true;
                    result = resume(result.call, answer);
                    continue;
                }
                // Keep the suspended call alive so the UI can present the form modal.
                return result;
            }
            if kind == "ai" {
                return result;
            }
            self.cancel_engine_call(is_wasm, result.call);
            let prompt = result.value.get("prompt").to_qstring();
            let title = result.value.get("title").to_qstring();
            let label = if !prompt.is_empty() { prompt } else { title };
            return CallResult {
                status: Status::Error,
                value: Variant::Null,
                error: if label.is_empty() {
                    format!("Extension requested interactive input ({kind}).")
                } else {
                    format!("Extension requested interactive input ({kind}): {label}")
                },
                call: 0,
            };
        }
        result
    }

    fn eval_macro(
        &mut self,
        extension_id: &str,
        macro_name: &str,
        arguments: &str,
        page_path: Option<&str>,
    ) -> ExtMacroEvalResultDto {
        let run_id = match self.callable_id(extension_id) {
            Ok(id) => id,
            Err(denied) => {
                return ExtMacroEvalResultDto {
                    ok: false,
                    text: String::new(),
                    state: denied.state.to_owned(),
                    error: Some(denied.message),
                };
            }
        };
        let ext_id = run_id.as_str();
        let name = macro_name.trim();
        let is_wasm = self.wasm_engine.is_loaded(ext_id);
        let parsed_args: Vec<Variant> = brulion_markdown::macro_arguments(arguments)
            .into_iter()
            .map(Variant::String)
            .collect();
        let mut ctx = VariantMap::new();
        ctx.insert("args".into(), Variant::List(parsed_args));
        ctx.insert("text".into(), vtext(arguments.trim()));
        if let Some(p) = page_path.filter(|s| !s.trim().is_empty()) {
            ctx.insert("path".into(), vtext(p));
            ctx.insert("page".into(), vtext(brulion_util::paths::page_title(p)));
        }
        // Luau's budget is in milliseconds, a plugin's in instructions: `None` is that of a macro.
        let result = if is_wasm {
            self.wasm_engine.run_macro(ext_id, name, &ctx, None)
        } else {
            self.engine.run_macro(ext_id, name, &ctx, 2_000)
        };
        if result.status == Status::Ok {
            let text = if let Variant::Map(ref m) = result.value {
                m.get("text")
                    .or_else(|| m.get("value"))
                    .map(format_variant_output)
                    .unwrap_or_else(|| format_variant_output(&result.value))
            } else {
                format_variant_output(&result.value)
            };
            ExtMacroEvalResultDto {
                ok: true,
                text,
                state: "ok".to_owned(),
                error: None,
            }
        } else {
            ExtMacroEvalResultDto {
                ok: false,
                text: String::new(),
                state: "error".to_owned(),
                error: Some(if result.error.is_empty() {
                    format!("Macro '{ext_id}/{name}' failed.")
                } else {
                    result.error
                }),
            }
        }
    }

    /// Goes on with the call that asked question `call_id`; how far it came.
    fn answer_question(
        &mut self,
        call_id: i64,
        is_wasm: bool,
        cancelled: bool,
        answer_json: Option<&JsonValue>,
    ) -> CallStep {
        let started = Instant::now();
        self.begin_call();
        let owner = self.suspended_meta.remove(&(call_id, is_wasm));
        if cancelled {
            self.cancel_engine_call(is_wasm, call_id);
            return CallStep::Done(CallDone::Command(Box::new(ExtCommandResultDto {
                ok: true,
                output: "Cancelled".to_owned(),
                error: None,
                ..ExtCommandResultDto::failed(started, String::new())
            })));
        }
        let Some((extension, ai_rounds)) = owner else {
            return CallStep::Done(CallDone::Command(Box::new(ExtCommandResultDto::failed(
                started,
                "Suspended call could not be resumed.".to_owned(),
            ))));
        };
        let answer = answer_json
            .map(serde_json_to_variant)
            .unwrap_or(Variant::Null);
        let result = self.resume_engine_call(is_wasm, call_id, &answer);
        self.go_on(
            result,
            OpenCall {
                extension,
                origin: CallOrigin::Command,
                is_wasm,
                started,
                answers: GivenAnswers::default(),
                done: CallCapture::default(),
                ai_rounds,
            },
        )
    }
}

/// The calls of the tests that wait for no model.
#[cfg(test)]
impl VmSession {
    fn dispatch_action(
        &mut self,
        extension_id: &str,
        requested_view: Option<&str>,
        action_id: &str,
        payload: Option<&JsonValue>,
        form_state: Option<&JsonValue>,
    ) -> ExtActionResultDto {
        match self.start_action(extension_id, requested_view, action_id, payload, form_state) {
            CallStep::Done(CallDone::Action(result)) => *result,
            other => panic!("the action did not end: {other:?}"),
        }
    }

    fn run_command(
        &mut self,
        extension_id: &str,
        command_id: &str,
        args: Option<&JsonValue>,
    ) -> ExtCommandResultDto {
        match self.start_command(extension_id, command_id, args, None) {
            CallStep::Done(CallDone::Command(result)) => *result,
            other => panic!("the command did not end: {other:?}"),
        }
    }

    fn answer_suspended_question(
        &mut self,
        call_id: i64,
        is_wasm: bool,
        cancelled: bool,
        answer: Option<&JsonValue>,
    ) -> ExtCommandResultDto {
        match self.answer_question(call_id, is_wasm, cancelled, answer) {
            CallStep::Done(CallDone::Command(result)) => *result,
            other => panic!("the call did not end: {other:?}"),
        }
    }
}

fn variant_as_f64(value: &Variant) -> Option<f64> {
    match value {
        Variant::Int(n) => Some(*n as f64),
        Variant::Double(d) if d.is_finite() => Some(*d),
        Variant::String(s) => s.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
        _ => None,
    }
}

fn parse_question_field(item: &Variant, idx: usize) -> ExtQuestionFieldDto {
    let field = item.to_map();
    let key = field
        .get("key")
        .map(Variant::to_qstring)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("field_{idx}"));
    let label = field
        .get("label")
        .map(Variant::to_qstring)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| key.clone());
    let raw_val = field.get("value");
    let explicit_kind = field
        .get("kind")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let kind = if !explicit_kind.is_empty() {
        explicit_kind
    } else if matches!(raw_val, Some(Variant::Int(_) | Variant::Double(_)))
        || field.contains_key("step")
        || field.contains_key("min")
        || field.contains_key("max")
    {
        "number".to_owned()
    } else {
        "text".to_owned()
    };
    let placeholder = field
        .get("placeholder")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let unit = field
        .get("unit")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let value = raw_val
        .filter(|v| !v.is_null())
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let number_value = if kind == "number" {
        raw_val.and_then(variant_as_f64).unwrap_or(0.0)
    } else {
        0.0
    };
    let text_value = if kind == "number" {
        String::new()
    } else {
        value.clone()
    };
    let options = field
        .get("options")
        .map(VariantExt::to_list)
        .unwrap_or_default()
        .iter()
        .map(Variant::to_qstring)
        .collect();
    let min = field.get("min").and_then(variant_as_f64);
    let max = field.get("max").and_then(variant_as_f64);
    let step = field.get("step").and_then(variant_as_f64);

    ExtQuestionFieldDto {
        key,
        label,
        kind,
        placeholder,
        unit,
        text_value,
        number_value,
        value,
        options,
        min,
        max,
        step,
    }
}

struct ActionFeedback {
    toast: Option<String>,
    toast_tone: Option<String>,
    open_page: Option<String>,
}

fn extract_action_feedback(result: &CallResult) -> ActionFeedback {
    if result.ok() {
        match &result.value {
            Variant::String(s) if !s.trim().is_empty() => {
                return ActionFeedback {
                    toast: Some(s.clone()),
                    toast_tone: Some("neutral".to_owned()),
                    open_page: None,
                };
            }
            Variant::Map(map) => {
                let message = map
                    .get("message")
                    .map(Variant::to_qstring)
                    .filter(|s| !s.trim().is_empty());
                let tone = map
                    .get("tone")
                    .map(Variant::to_qstring)
                    .filter(|s| !s.trim().is_empty());
                let open_page = map
                    .get("button")
                    .map(VariantExt::to_map)
                    .and_then(|btn| btn.get("page").map(Variant::to_qstring))
                    .filter(|s| !s.trim().is_empty());
                if message.is_some() || open_page.is_some() {
                    return ActionFeedback {
                        toast: message,
                        toast_tone: tone,
                        open_page,
                    };
                }
            }
            _ => {}
        }
    }
    // `brulion.notify` delivers independently via OS notifications, Notification Center, and
    // `brulion://extension-notify`, so we never fall back to `notices.first()` as a fake toast.
    ActionFeedback {
        toast: None,
        toast_tone: None,
        open_page: None,
    }
}

// ---------------------------------------------------------------------------
// Dedicated VM Worker Actor (Send + Sync Tauri Managed State)
// ---------------------------------------------------------------------------

fn luau_contribution_to_dto(
    ext_id: &str,
    ext_title: &str,
    c: &Contribution,
) -> ExtensionContributionDto {
    let (action_kind, target) = if !c.command.is_empty() {
        (Some("command".to_owned()), Some(c.command.clone()))
    } else if !c.view.is_empty() {
        (Some("view".to_owned()), Some(c.view.clone()))
    } else if !c.page.is_empty() {
        (Some("page".to_owned()), Some(c.page.clone()))
    } else if !c.run.is_empty() {
        (Some("run".to_owned()), Some(c.run.clone()))
    } else if !c.insert.is_empty() {
        (Some("insert".to_owned()), Some(c.insert.clone()))
    } else {
        (None, None)
    };
    ExtensionContributionDto {
        extension: ext_id.to_owned(),
        extension_title: ext_title.to_owned(),
        id: c.id.clone(),
        slot: c.slot.clone(),
        label: c.label.clone(),
        icon: if c.icon.is_empty() {
            "puzzle".to_owned()
        } else {
            c.icon.clone()
        },
        title: if c.tooltip.is_empty() {
            c.label.clone()
        } else {
            c.tooltip.clone()
        },
        action_kind,
        target,
        tone: (!c.tone.is_empty()).then(|| c.tone.clone()),
        order: Some(c.order.round() as i32),
    }
}

type LiveLoadReply = Result<LiveLoadOutcome, String>;

enum WorkerCommand {
    List {
        notebook: Option<VmNotebook>,
        locale: String,
        enabled_map: EnabledMap,
        dark: bool,
        reply: mpsc::Sender<Result<(ExtVmListDto, Option<ExtensionAppOverlayDto>), String>>,
    },
    RenderView {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        extension_id: String,
        view_id: Option<String>,
        params: Option<JsonValue>,
        reply: mpsc::Sender<Result<ExtViewResultDto, String>>,
    },
    DispatchAction {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        extension_id: String,
        view_id: Option<String>,
        action_id: String,
        payload: Option<JsonValue>,
        form_state: Option<JsonValue>,
        reply: mpsc::Sender<Result<CallStep, String>>,
    },
    RunCommand {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        extension_id: String,
        command_id: String,
        args: Option<JsonValue>,
        /// The name of the page on screen (`ctx.page`).
        page: Option<String>,
        reply: mpsc::Sender<Result<CallStep, String>>,
    },
    EvalConsole {
        notebook: VmNotebook,
        /// `None`: whatever language the session already runs in.
        locale: Option<String>,
        /// `None`: the switches the session already has (the built-ins on and the notebook's
        /// own extensions off when it is new).
        enabled_map: Option<EnabledMap>,
        code: String,
        extension_id: Option<String>,
        reply: mpsc::Sender<Result<ExtConsoleResultDto, String>>,
    },
    EvalMacro {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        extension_id: String,
        macro_name: String,
        arguments: String,
        page_path: Option<String>,
        reply: mpsc::Sender<Result<ExtMacroEvalResultDto, String>>,
    },
    AnswerQuestion {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        call_id: i64,
        is_wasm: bool,
        cancelled: bool,
        answer: Option<JsonValue>,
        reply: mpsc::Sender<Result<CallStep, String>>,
    },
    /// The model's answer to the `brulion.ai` call `ticket`.
    AnswerModel {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        ticket: u64,
        answer: VariantMap,
        /// [`ReactionFeed::switches`] before the app was asked.
        switches: u64,
        /// `None`: the call is gone.
        reply: mpsc::Sender<Result<Option<CallStep>, String>>,
    },
    /// Nobody waits for the call `ticket` any longer.
    GiveUpModel { ticket: u64 },
    /// Nobody can answer the questions extensions ask any longer.
    CancelQuestions,
    /// Runs the reactions to what the feed has in the session of `notebook`; without one there is nothing
    /// that could react.
    React {
        notebook: VmNotebook,
        switches: Vec<(String, bool)>,
        reply: mpsc::Sender<ReactionRound>,
    },
    LoadLive {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        dark: bool,
        spec: LiveExtensionSnapshot,
        reply: mpsc::Sender<LiveLoadReply>,
    },
    UnloadLive {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        dark: bool,
        id: String,
        reply: mpsc::Sender<Result<(LiveUnloadResultDto, ExtensionAppOverlayDto), String>>,
    },
    ReloadAll {
        notebook: VmNotebook,
        locale: Option<String>,
        enabled_map: Option<EnabledMap>,
        dark: bool,
        reply: mpsc::Sender<Result<(LiveReloadResultDto, ExtensionAppOverlayDto), String>>,
    },
    ListTimers {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        reply: mpsc::Sender<Result<ExtTimersEventDto, String>>,
    },
    StopTimer {
        notebook: VmNotebook,
        locale: String,
        enabled_map: EnabledMap,
        id: String,
        reply: mpsc::Sender<Result<ExtTimersEventDto, String>>,
    },
}

/// The session of `notebook`, following the files on disk, the notebook's device state and the
/// switches of this request: a new one only for another notebook, device state folder or
/// language; otherwise the one that is there, where only the extensions whose code or state
/// changed are loaded or unloaded.
fn ensure_session<'a>(
    slot: &'a mut Option<VmSession>,
    notebook: &VmNotebook,
    locale: Option<&str>,
    enabled_map: Option<&EnabledMap>,
    shared: &SharedVmState,
) -> Result<&'a mut VmSession, String> {
    let norm_root = normalize_root_str(&notebook.root);
    let norm_locale = match (locale, slot.as_ref()) {
        (Some(wanted), _) => normalize_locale(Some(wanted)),
        (None, Some(existing)) => existing.locale.clone(),
        (None, None) => normalize_locale(None),
    };
    let reusable = slot.as_ref().is_some_and(|s| {
        s.vault_root == norm_root
            && s.device_state == notebook.device_state
            && s.locale == norm_locale
    });
    if reusable {
        if let Some(existing) = slot.as_mut() {
            existing.follow(enabled_map);
            existing.switches_known |= enabled_map.is_some();
        }
    } else {
        // The switches and live overrides outlive a change of language on the same notebook;
        // another notebook starts fresh from its own.
        let same_vault = slot.as_ref().is_some_and(|s| s.vault_root == norm_root);
        let map = enabled_map
            .cloned()
            .or_else(|| {
                slot.as_ref()
                    .filter(|_| same_vault)
                    .map(|s| s.enabled_map.clone())
            })
            .unwrap_or_default();
        let carried_live = if same_vault {
            slot.as_ref()
                .map(|s| s.live_overrides.clone())
                .unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        let switches_known = enabled_map.is_some()
            || (same_vault && slot.as_ref().is_some_and(|s| s.switches_known));
        let earlier = slot.take().and_then(|mut s| {
            s.keep_spent(shared);
            same_vault.then(|| {
                // (The new session begins with the notes as they are now: what changed is found
                // here.)
                s.sync_from_disk();
                s.settle(1);
                s.reactions
            })
        });
        let mut opened = VmSession::open_with_shared(
            &VmNotebook {
                root: norm_root,
                device_state: notebook.device_state.clone(),
            },
            &norm_locale,
            map,
            shared.clone(),
            carried_live,
        )?;
        opened.switches_known = switches_known;
        if let Some(reactions) = earlier {
            opened.reactions.carry_on(reactions);
        }
        *slot = Some(opened);
    }
    slot.as_mut()
        .ok_or_else(|| "Luau VM session unavailable".to_owned())
}

fn list_without_vault(locale: &str, enabled_map: &EnabledMap) -> ExtVmListDto {
    let lang = normalize_locale(Some(locale));
    let extensions = builtin_extensions()
        .into_iter()
        .map(|b| {
            let id = b.extension.id;
            let enabled = builtin_enabled(enabled_map, &id);
            ExtensionRuntimeDto {
                name: builtin_name(&id, &lang),
                description: builtin_description(&id, &lang),
                builtin: true,
                enabled,
                state: if enabled { "running" } else { "off" }.to_owned(),
                permissions: b.extension.permissions,
                path: None,
                commands: Vec::new(),
                views: Vec::new(),
                errors: Vec::new(),
                hooks: Vec::new(),
                reactions_stopped: None,
                live: None,
                id,
            }
        })
        .collect();
    ExtVmListDto {
        available: true,
        vm_version: Engine::version(),
        extensions,
        active_vault_path: None,
    }
}

fn vm_worker_loop(rx: mpsc::Receiver<WorkerCommand>, shared: SharedVmState) {
    let mut session: Option<VmSession> = None;

    while let Ok(cmd) = rx.recv() {
        match cmd {
            WorkerCommand::List {
                notebook,
                locale,
                enabled_map,
                dark,
                reply,
            } => {
                let res = match notebook {
                    Some(notebook) => ensure_session(
                        &mut session,
                        &notebook,
                        Some(&locale),
                        Some(&enabled_map),
                        &shared,
                    )
                    .map(|s| (s.list_dto(), Some(s.collect_host_overlay(dark)))),
                    None => {
                        if let Some(closed) = session.take() {
                            closed.keep_spent(&shared);
                        }
                        let mut reg = shared
                            .live_registry
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        *reg = LiveRegistryState::default();
                        Ok((list_without_vault(&locale, &enabled_map), None))
                    }
                };
                // (The window answers the list with whether reactions may run and what it shows.)
                shared.feed.reported(report_of(session.as_ref()));
                let _ = reply.send(res);
            }
            WorkerCommand::RenderView {
                notebook,
                locale,
                enabled_map,
                extension_id,
                view_id,
                params,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.render_view(&extension_id, view_id.as_deref(), params.as_ref()));
                let _ = reply.send(res);
            }
            WorkerCommand::DispatchAction {
                notebook,
                locale,
                enabled_map,
                extension_id,
                view_id,
                action_id,
                payload,
                form_state,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| {
                    s.start_action(
                        &extension_id,
                        view_id.as_deref(),
                        &action_id,
                        payload.as_ref(),
                        form_state.as_ref(),
                    )
                });
                let _ = reply.send(res);
            }
            WorkerCommand::RunCommand {
                notebook,
                locale,
                enabled_map,
                extension_id,
                command_id,
                args,
                page,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| {
                    s.start_command(&extension_id, &command_id, args.as_ref(), page.as_deref())
                });
                let _ = reply.send(res);
            }
            WorkerCommand::EvalConsole {
                notebook,
                locale,
                enabled_map,
                code,
                extension_id,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.eval_console(&code, extension_id.as_deref()));
                let _ = reply.send(res);
            }
            WorkerCommand::EvalMacro {
                notebook,
                locale,
                enabled_map,
                extension_id,
                macro_name,
                arguments,
                page_path,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| {
                    s.eval_macro(&extension_id, &macro_name, &arguments, page_path.as_deref())
                });
                let _ = reply.send(res);
            }
            WorkerCommand::AnswerQuestion {
                notebook,
                locale,
                enabled_map,
                call_id,
                is_wasm,
                cancelled,
                answer,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.answer_question(call_id, is_wasm, cancelled, answer.as_ref()));
                let _ = reply.send(res);
            }
            WorkerCommand::AnswerModel {
                notebook,
                locale,
                enabled_map,
                ticket,
                answer,
                switches,
                reply,
            } => {
                // (Following the switches and the files first: an extension switched off or
                // changed meanwhile is unloaded here, and its call with it.)
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.answer_model(ticket, answer, switches));
                let _ = reply.send(res);
            }
            WorkerCommand::GiveUpModel { ticket } => {
                if let Some(open) = session.as_mut() {
                    open.give_up_model(ticket);
                }
            }
            WorkerCommand::CancelQuestions => {
                if let Some(open) = session.as_mut() {
                    open.cancel_questions(|_| true);
                }
            }
            WorkerCommand::React {
                notebook,
                switches,
                reply,
            } => {
                let (round, left) = match session.as_mut().filter(|open| open.is_of(&notebook)) {
                    // (Something came in between while this waited: the feed keeps its news.)
                    Some(open) => match shared.feed.take_for(&notebook) {
                        Some(news) => (open.react(switches, news), open.report()),
                        None => (ReactionRound::default(), open.report()),
                    },
                    None => (ReactionRound::default(), VmReport::default()),
                };
                // (Whoever asked decides on the next round by what this one left.)
                shared.feed.reported(left);
                let _ = reply.send(round);
            }
            WorkerCommand::LoadLive {
                notebook,
                locale,
                enabled_map,
                dark,
                spec,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.load_live_extension(spec, dark));
                let _ = reply.send(res);
            }
            WorkerCommand::UnloadLive {
                notebook,
                locale,
                enabled_map,
                dark,
                id,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.unload_live_extension(&id, dark));
                let _ = reply.send(res);
            }
            WorkerCommand::ReloadAll {
                notebook,
                locale,
                enabled_map,
                dark,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    locale.as_deref(),
                    enabled_map.as_ref(),
                    &shared,
                )
                .map(|s| s.reload_all(enabled_map.as_ref(), dark));
                let _ = reply.send(res);
            }
            WorkerCommand::ListTimers {
                notebook,
                locale,
                enabled_map,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.list_timers_dto());
                let _ = reply.send(res);
            }
            WorkerCommand::StopTimer {
                notebook,
                locale,
                enabled_map,
                id,
                reply,
            } => {
                let res = ensure_session(
                    &mut session,
                    &notebook,
                    Some(&locale),
                    Some(&enabled_map),
                    &shared,
                )
                .map(|s| s.stop_timer_by_id(&id));
                let _ = reply.send(res);
            }
        }
        // (Each change is saved as it is made; this retries one that failed.)
        if let Some(open) = session.as_mut() {
            open.settle(1);
            open.persist_device_state();
        }
        shared.feed.reported(report_of(session.as_ref()));
    }
}

/// The note an extension's code is in, by its id.
fn own_page(id: &str) -> Option<&str> {
    id.strip_prefix("page:")
        .or_else(|| id.strip_prefix("wasm:"))
}

fn report_of(session: Option<&VmSession>) -> VmReport {
    session.map(VmSession::report).unwrap_or_default()
}

/// Thread-safe handle to the lazily spawned sandboxed Luau VM worker thread.
pub struct ExtensionsVmRuntime {
    sender: Mutex<Option<mpsc::Sender<WorkerCommand>>>,
    shared: SharedVmState,
}

impl fmt::Debug for ExtensionsVmRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtensionsVmRuntime")
            .finish_non_exhaustive()
    }
}

impl Default for ExtensionsVmRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionsVmRuntime {
    pub fn new() -> Self {
        Self {
            sender: Mutex::new(None),
            shared: SharedVmState::default(),
        }
    }

    /// Attaches the live Tauri `AppHandle` host bridge so `brulion.app.*` operations read real
    /// window state, commands, and device settings and execute UI actions.
    pub(crate) fn attach_app<R: Runtime>(&self, app: &AppHandle<R>) {
        *self
            .shared
            .host_bridge
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(TauriAppHostBridge(app.clone())));
    }

    /// Whether an extension loaded for this run (`app load`) runs under `id`.
    pub(crate) fn is_live(&self, id: &str) -> bool {
        self.shared
            .live_registry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running_ids
            .iter()
            .any(|running| running == id)
    }

    /// What tells the reactions of what happens in the app.
    pub fn feed(&self) -> &Arc<ReactionFeed> {
        &self.shared.feed
    }

    /// Runs the reactions to what the feed has in the session of `notebook`.
    pub(crate) fn react_blocking(
        &self,
        notebook: &VmNotebook,
        switches: Vec<(String, bool)>,
    ) -> Result<ReactionRound, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::React {
            notebook: notebook.clone(),
            switches,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())
    }

    pub(crate) fn set_ai_model(&self, model: VariantMap) {
        *self
            .shared
            .ai_model
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = model;
    }

    /// The page that shows the questions of extensions was loaded again: those it showed are
    /// gone from the screen, and with them whoever could answer.
    pub fn questions_lost(&self) {
        // (Without a worker nothing asks.)
        if let Some(worker) = &*self.sender.lock().unwrap_or_else(|e| e.into_inner())
            && worker.send(WorkerCommand::CancelQuestions).is_err()
        {
            log::warn!("extensions: the VM's thread has ended");
        }
    }

    fn send(&self, cmd: WorkerCommand) -> Result<(), String> {
        let mut guard = self.sender.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.as_ref() {
            match tx.send(cmd) {
                Ok(()) => return Ok(()),
                Err(mpsc::SendError(returned)) => {
                    *guard = None;
                    let tx = spawn_vm_worker(self.shared.clone())?;
                    tx.send(returned)
                        .map_err(|_| "Luau VM worker failed to accept request".to_owned())?;
                    *guard = Some(tx);
                    return Ok(());
                }
            }
        }
        let tx = spawn_vm_worker(self.shared.clone())?;
        tx.send(cmd)
            .map_err(|_| "Luau VM worker failed to accept request".to_owned())?;
        *guard = Some(tx);
        Ok(())
    }
}

fn spawn_vm_worker(shared: SharedVmState) -> Result<mpsc::Sender<WorkerCommand>, String> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("brulion-luau-vm".to_owned())
        .spawn(move || vm_worker_loop(rx, shared))
        .map_err(|e| format!("Cannot spawn Luau VM worker thread: {e}"))?;
    Ok(tx)
}

// ---------------------------------------------------------------------------
// Offline Gym Log Exercise Catalog (`brulion-app-shell`'s `gym.exercises`)
// ---------------------------------------------------------------------------

/// The bundled Gym Log exercise catalog searched by `brulion-app-shell` (`gym.exercises`, the same
/// search the browser WASM build runs); an absent locale is Polish.
pub fn search_exercises(
    query: Option<&str>,
    muscle_group: Option<&str>,
    locale: Option<&str>,
    limit: Option<usize>,
) -> GymExercisesResult {
    let params = GymExercisesParams {
        query: query.map(str::to_owned),
        muscle_group: muscle_group.map(str::to_owned),
        locale: locale.map(str::to_owned),
        limit,
        ..GymExercisesParams::default()
    };
    search_gym_exercises(&params, UiLanguage::Pl)
}

// ---------------------------------------------------------------------------
// Tauri AppBackend coordination helpers
// ---------------------------------------------------------------------------

struct BackendContextSnapshot {
    notebook: Option<VmNotebook>,
    locale: String,
    enabled_map: EnabledMap,
    dark: bool,
}

/// The switches of every extension `extensions.list` knows, by its id there (a built-in's own,
/// `wasm:<path>`, `page:<path>`): the ids this VM lists its extensions by, too.
fn enabled_map_of(backend: &mut AppBackend) -> EnabledMap {
    let mut enabled_map = HashMap::new();
    if let Ok(val) = backend.dispatch("extensions.list", JsonValue::Null)
        && let Some(items) = val.get("extensions").and_then(JsonValue::as_array)
    {
        for item in items {
            if let Some(id) = item.get("id").and_then(JsonValue::as_str)
                && let Some(enabled) = item.get("enabled").and_then(JsonValue::as_bool)
            {
                enabled_map.insert(id.to_owned(), enabled);
            }
        }
    }
    enabled_map
}

/// What a request to the VM needs of the app. Refused with the shell's `locked` while App Lock is
/// engaged: every command of the window that runs code or tells of the notebook comes by here
/// (the remote control refuses a locked app's requests itself).
fn read_backend_context<R: Runtime>(
    app: &AppHandle<R>,
    requested_locale: Option<&str>,
) -> Result<BackendContextSnapshot, String> {
    let state = app.state::<Mutex<AppBackend>>();
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    if backend.is_locked() {
        return Err(RpcError::locked("Unlock the app before running extensions.").to_string());
    }
    let notebook = VmNotebook::of_backend(&backend);

    let settings_val = backend.dispatch("settings.get", JsonValue::Null).ok();
    let locale = if let Some(loc) = requested_locale.map(str::trim).filter(|s| !s.is_empty()) {
        normalize_locale(Some(loc))
    } else {
        let detected = settings_val.as_ref().and_then(|v| {
            v.get("language")
                .and_then(JsonValue::as_str)
                .map(str::to_owned)
        });
        normalize_locale(detected.as_deref())
    };
    // As the remote control reads it for the same overlay (`app load`): the look on screen, which
    // for the theme "system" is not in the theme's name.
    let dark = backend.settings_snapshot().dark;

    let enabled_map = enabled_map_of(&mut backend);
    let ai_config = backend.ai_config();
    drop(backend);
    let vm = app.state::<ExtensionsVmRuntime>();
    vm.attach_app(app);
    vm.set_ai_model(ai_model_info(app, &ai_config));

    Ok(BackendContextSnapshot {
        notebook,
        locale,
        enabled_map,
        dark,
    })
}

/// What `brulion.aiModel()` tells of the model of Settings → AI — no key, no address; empty
/// (`nil`) without a provider.
pub(crate) fn ai_model_info<R: Runtime>(
    app: &AppHandle<R>,
    config: &PersistedAiConfig,
) -> VariantMap {
    if config.provider == AiProviderKind::None {
        return VariantMap::new();
    }
    let model = effective_model_for(config);
    let local = (config.provider == AiProviderKind::Local)
        .then(|| {
            let dir = models_dir_for(app, ModelKind::Llm).ok()?;
            resolve_local_model(&dir, &model)
        })
        .flatten();
    let settings = brulion_ai::Settings {
        provider: config.provider.as_str().to_owned(),
        model,
        ..brulion_ai::Settings::default()
    };
    let context = i32::try_from(config.local_context_tokens).unwrap_or(i32::MAX);
    brulion_ai::local::model_info(&settings, local.as_ref(), context)
}

fn push_host_overlay_to_backend<R: Runtime>(
    app: &AppHandle<R>,
    overlay: Option<ExtensionAppOverlayDto>,
) {
    let events = {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        // (The window asks for the list after every `extensions.changed`: only news is told.)
        backend.update_host_extension_overlay(overlay)
    };
    for ev in events {
        let _ = app.emit(SHELL_EVENT, ev);
    }
}

/// Has the app follow the notes extensions wrote and tells the windows.
pub(crate) fn show_extension_writes<R: Runtime>(
    app: &AppHandle<R>,
    vault_root: &str,
    mutated_paths: &[String],
) {
    if mutated_paths.is_empty() {
        return;
    }
    let events = {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.on_extension_writes(vault_root, mutated_paths);
        backend.drain_events()
    };
    for ev in events {
        if let Err(e) = app.emit(SHELL_EVENT, ev) {
            log::warn!("cannot emit {SHELL_EVENT} after an extension's write: {e}");
        }
    }
}

async fn refresh_backend_if_mutated<R: Runtime>(
    app: &AppHandle<R>,
    vault_root: String,
    mutated_paths: &[String],
) {
    if mutated_paths.is_empty() {
        return;
    }
    let (app, paths) = (app.clone(), mutated_paths.to_vec());
    let shown = tauri::async_runtime::spawn_blocking(move || {
        show_extension_writes(&app, &vault_root, &paths);
    })
    .await;
    if let Err(e) = shown {
        log::warn!("failed to refresh AppBackend after Luau extension write: {e}");
    }
}

// ---------------------------------------------------------------------------
// 6 Tauri IPC Commands
// ---------------------------------------------------------------------------

/// Loads or reloads built-in and vault Luau extensions inside the sandboxed VM and returns
/// runtime metadata, registered commands, views, and any load errors.
#[tauri::command]
pub async fn ext_vm_list<R: Runtime>(
    app: AppHandle<R>,
    locale: Option<String>,
) -> Result<ExtVmListDto, String> {
    tauri::async_runtime::spawn_blocking(move || list_blocking(&app, locale.as_deref()))
        .await
        .map_err(|e| format!("ext_vm_list worker failed: {e}"))?
}

/// Every extension as the VM knows it.
pub(crate) fn list_blocking<R: Runtime>(
    app: &AppHandle<R>,
    locale: Option<&str>,
) -> Result<ExtVmListDto, String> {
    let ctx = read_backend_context(app, locale)?;
    let runtime = app.state::<ExtensionsVmRuntime>();
    let (tx, rx) = mpsc::channel();
    runtime.send(WorkerCommand::List {
        notebook: ctx.notebook,
        locale: ctx.locale,
        enabled_map: ctx.enabled_map,
        dark: ctx.dark,
        reply: tx,
    })?;
    let (list, overlay) = rx
        .recv()
        .map_err(|_| "Luau VM worker disconnected".to_owned())??;
    push_host_overlay_to_backend(app, overlay);
    Ok(list)
}

/// Renders an extension's live declarative Luau view (`viewtree`) into a safe `ExtNodeDto` tree.
#[tauri::command]
pub async fn ext_vm_render_view<R: Runtime>(
    app: AppHandle<R>,
    extension_id: String,
    view_id: Option<String>,
    locale: Option<String>,
    theme: Option<String>,
    params: Option<JsonValue>,
) -> Result<ExtViewResultDto, String> {
    let _ = theme;
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, locale.as_deref())?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::RenderView {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            extension_id,
            view_id,
            params,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_render_view worker failed: {e}"))?
}

/// Dispatches an interactive view action inside the sandboxed Luau VM, flushes any vault file
/// writes, refreshes `AppBackend` and emits `vault.changed`, and returns the freshly re-rendered
/// view plus toast feedback and mutated paths.
#[tauri::command]
pub async fn ext_vm_dispatch_action<R: Runtime>(
    app: AppHandle<R>,
    extension_id: String,
    view_id: Option<String>,
    action_id: String,
    payload: Option<JsonValue>,
    form_state: Option<JsonValue>,
) -> Result<ExtActionResultDto, String> {
    let done = call_extension(&app, MODEL_TIME, move |ctx, notebook, reply| {
        WorkerCommand::DispatchAction {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            extension_id,
            view_id,
            action_id,
            payload,
            form_state,
            reply,
        }
    })
    .await?;
    match done {
        CallDone::Action(result) => Ok(*result),
        CallDone::Command(_) | CallDone::Reaction(_) => {
            Err("ext_vm_dispatch_action got another call's result".to_owned())
        }
    }
}

/// Executes a named Luau extension command in the sandboxed VM and refreshes `AppBackend` when
/// vault notes are mutated.
#[tauri::command]
pub async fn ext_vm_run_command<R: Runtime>(
    app: AppHandle<R>,
    extension_id: String,
    command_id: String,
    args: Option<JsonValue>,
    page: Option<String>,
) -> Result<ExtCommandResultDto, String> {
    run_command_within(&app, MODEL_TIME, extension_id, command_id, args, page).await
}

/// [`ext_vm_run_command`], each answer of the model within `model_time`.
pub(crate) async fn run_command_within<R: Runtime>(
    app: &AppHandle<R>,
    model_time: Duration,
    extension_id: String,
    command_id: String,
    args: Option<JsonValue>,
    page: Option<String>,
) -> Result<ExtCommandResultDto, String> {
    let done = call_extension(app, model_time, move |ctx, notebook, reply| {
        WorkerCommand::RunCommand {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            extension_id,
            command_id,
            args,
            page,
            reply,
        }
    })
    .await?;
    command_result(done)
}

fn command_result(done: CallDone) -> Result<ExtCommandResultDto, String> {
    match done {
        CallDone::Command(result) => Ok(*result),
        CallDone::Action(_) | CallDone::Reaction(_) => {
            Err("a command got another call's result".to_owned())
        }
    }
}

/// Starts a call into an extension on the VM's thread and sees it to its end — or to a question
/// for the user —, answering its `brulion.ai` on the way without that thread. The notes it wrote
/// are shown (`vault.changed`) as they come.
async fn call_extension<R, F>(
    app: &AppHandle<R>,
    model_time: Duration,
    command: F,
) -> Result<CallDone, String>
where
    R: Runtime,
    F: FnOnce(
            BackendContextSnapshot,
            VmNotebook,
            mpsc::Sender<Result<CallStep, String>>,
        ) -> WorkerCommand
        + Send
        + 'static,
{
    let app_for_work = app.clone();
    let (notebook, step) = tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None)?;
        let notebook = ctx
            .notebook
            .clone()
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let (tx, rx) = mpsc::channel();
        app_for_work
            .state::<ExtensionsVmRuntime>()
            .send(command(ctx, notebook.clone(), tx))?;
        let step = rx
            .recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())??;
        Ok::<_, String>((notebook, step))
    })
    .await
    .map_err(|e| format!("extension call failed: {e}"))??;
    see_through(app, &notebook, step, model_time).await
}

/// Sees a call of an extension that came as far as `step` to its end — or to a question for the
/// user —, answering its `brulion.ai` on the way.
async fn see_through<R: Runtime>(
    app: &AppHandle<R>,
    notebook: &VmNotebook,
    mut step: CallStep,
    model_time: Duration,
) -> Result<CallDone, String> {
    let mut done = loop {
        let (mut ticket, origin) = match step {
            CallStep::Done(done) => break done,
            CallStep::Model { ticket, origin } => (ticket, origin),
        };
        refresh_backend_if_mutated(app, notebook.root.clone(), &ticket.mutated_paths).await;
        let answered = match model_answer(app, notebook, &mut ticket, model_time).await {
            Some(answer) => {
                let app_for_work = app.clone();
                let (id, notebook) = (ticket.id, notebook.clone());
                tauri::async_runtime::spawn_blocking(move || {
                    answer_model_in_vm(&app_for_work, notebook, id, answer)
                })
                .await
                .map_err(|e| format!("extension call failed: {e}"))??
            }
            None => None,
        };
        match answered {
            Some(next) => step = next,
            None => {
                let _ = app
                    .state::<ExtensionsVmRuntime>()
                    .send(WorkerCommand::GiveUpModel { ticket: ticket.id });
                break call_given_up(&origin, &ticket.extension);
            }
        }
    };
    let mutated = match &done {
        CallDone::Action(result) => &result.mutated_paths,
        CallDone::Command(result) => &result.mutated_paths,
        CallDone::Reaction(done) => &done.mutated_paths,
    };
    refresh_backend_if_mutated(app, notebook.root.clone(), mutated).await;
    let app_actions = match &mut done {
        CallDone::Action(result) if result.ok && result.question.is_none() => {
            std::mem::take(&mut result.app_actions)
        }
        CallDone::Command(result) if result.ok && result.question.is_none() => {
            std::mem::take(&mut result.app_actions)
        }
        _ => Vec::new(),
    };
    if !app_actions.is_empty() {
        let app_for_actions = app.clone();
        let applied = tauri::async_runtime::spawn_blocking(move || {
            apply_pending_app_actions(&app_for_actions, app_actions)
        })
        .await
        .map_err(|e| format!("failed to apply brulion.app actions: {e}"))?;
        if let Err(err) = applied {
            match &mut done {
                CallDone::Action(result) => {
                    result.ok = false;
                    result.error = Some(err);
                }
                CallDone::Command(result) => {
                    result.ok = false;
                    result.error = Some(err);
                }
                CallDone::Reaction(_) => {
                    log::warn!("brulion.app action failed after reaction: {err}");
                }
            }
        }
    }
    Ok(done)
}

/// Asks the model for the reaction `waiting` of `notebook` and sees it to its end: the messages
/// it has for the user.
pub(crate) async fn answer_reaction<R: Runtime>(
    app: &AppHandle<R>,
    notebook: &VmNotebook,
    waiting: WaitingReaction,
) -> Vec<String> {
    match see_through(app, notebook, waiting.0, MODEL_TIME).await {
        Ok(CallDone::Reaction(done)) => done.notices,
        Ok(CallDone::Action(_) | CallDone::Command(_)) => Vec::new(),
        Err(e) => {
            log::error!("an extension's reaction did not come to its end: {e}");
            Vec::new()
        }
    }
}

/// Gives the VM the model's answer to the call `ticket` of `notebook`; `None` when that call is
/// gone: the app is locked, another notebook is open, or the extension was unloaded.
fn answer_model_in_vm<R: Runtime>(
    app: &AppHandle<R>,
    notebook: VmNotebook,
    ticket: u64,
    answer: VariantMap,
) -> Result<Option<CallStep>, String> {
    // (Before the app is asked: what is switched after that is seen when the answer is used.)
    let switches = app.state::<ExtensionsVmRuntime>().feed().switches();
    let Ok(ctx) = read_backend_context(app, None) else {
        return Ok(None);
    };
    if ctx.notebook.as_ref() != Some(&notebook) {
        return Ok(None);
    }
    let (tx, rx) = mpsc::channel();
    app.state::<ExtensionsVmRuntime>()
        .send(WorkerCommand::AnswerModel {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            ticket,
            answer,
            switches,
            reply: tx,
        })?;
    rx.recv()
        .map_err(|_| "Luau VM worker disconnected".to_owned())?
}

/// Evaluates an ad-hoc Luau snippet synchronously on the VM worker thread (used by `ipc_server`).
impl ExtensionsVmRuntime {
    #[cfg(any(
        all(unix, not(any(target_os = "android", target_os = "ios"))),
        windows,
        test,
        feature = "e2e"
    ))]
    pub(crate) fn eval_console_with_actions_blocking(
        &self,
        notebook: Option<&VmNotebook>,
        code: &str,
        extension_id: Option<&str>,
    ) -> (ExtConsoleResultDto, Vec<PendingAppAction>) {
        let mut res = self.eval_console_blocking(notebook, code, extension_id);
        let actions = std::mem::take(&mut res.app_actions);
        (res, actions)
    }

    pub fn eval_console_blocking(
        &self,
        notebook: Option<&VmNotebook>,
        code: &str,
        extension_id: Option<&str>,
    ) -> ExtConsoleResultDto {
        let Some(notebook) = notebook else {
            return ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: 0,
                mutated_paths: Vec::new(),
                error: Some("No active vault is open.".to_owned()),
                app_actions: Vec::new(),
            };
        };
        let (tx, rx) = mpsc::channel();
        // The remote control names no language and has no switches at hand: the session keeps
        // its own (a new one runs the built-ins only).
        if let Err(e) = self.send(WorkerCommand::EvalConsole {
            notebook: notebook.clone(),
            locale: None,
            enabled_map: None,
            code: code.to_owned(),
            extension_id: extension_id.map(str::to_owned),
            reply: tx,
        }) {
            return ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: 0,
                mutated_paths: Vec::new(),
                error: Some(e),
                app_actions: Vec::new(),
            };
        }
        match rx.recv() {
            Ok(Ok(res)) => res,
            Ok(Err(e)) => ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: 0,
                mutated_paths: Vec::new(),
                error: Some(e),
                app_actions: Vec::new(),
            },
            Err(_) => ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: 0,
                mutated_paths: Vec::new(),
                error: Some("Luau VM worker disconnected".to_owned()),
                app_actions: Vec::new(),
            },
        }
    }

    /// Returns numbered Luau console lines from the bounded ring buffer (`app console`).
    pub fn console_lines(&self, since: Option<u64>, limit: usize) -> ExtConsoleHistoryDto {
        self.shared
            .console_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .query(since, limit)
    }

    /// Appends a line directly to the bounded Luau console ring buffer.
    pub fn record_console_line(&self, kind: &str, text: &str, source: &str) -> u64 {
        self.shared
            .console_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(kind, text, source)
    }

    /// Returns all currently active live IPC extensions (`app extensions` -> `live`).
    pub fn list_live_blocking(&self) -> Vec<LiveExtensionInfoDto> {
        self.shared
            .live_registry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extensions
            .values()
            .cloned()
            .collect()
    }

    /// Returns all UI contributions declared by currently active live IPC extensions
    /// (optionally filtered to `slot`).
    pub fn live_contributions(&self, slot: Option<&str>) -> Vec<ExtensionContributionDto> {
        let reg = self
            .shared
            .live_registry
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reg.contributions
            .iter()
            .filter(|c| slot.is_none_or(|wanted| c.slot == wanted))
            .cloned()
            .collect()
    }

    /// Loads or replaces a live Luau extension in the active VM session (`app load`).
    pub fn load_live_blocking(
        &self,
        notebook: &VmNotebook,
        dark: bool,
        spec: LiveExtensionSnapshot,
    ) -> Result<LiveLoadOutcome, String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::LoadLive {
            notebook: notebook.clone(),
            locale: None,
            enabled_map: None,
            dark,
            spec,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    }

    /// Unloads a live Luau extension and restores any shadowed page/built-in (`app unload`).
    pub fn unload_live_blocking(
        &self,
        notebook: &VmNotebook,
        dark: bool,
        id: &str,
    ) -> Result<(LiveUnloadResultDto, ExtensionAppOverlayDto), String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::UnloadLive {
            notebook: notebook.clone(),
            locale: None,
            enabled_map: None,
            dark,
            id: id.to_owned(),
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    }

    /// Reloads all vault and built-in extensions from disk while keeping live extensions (`app reload`).
    pub fn reload_blocking(
        &self,
        notebook: &VmNotebook,
        dark: bool,
    ) -> Result<(LiveReloadResultDto, ExtensionAppOverlayDto), String> {
        let (tx, rx) = mpsc::channel();
        self.send(WorkerCommand::ReloadAll {
            notebook: notebook.clone(),
            locale: None,
            enabled_map: None,
            dark,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    }
}

/// Evaluates an ad-hoc Luau snippet inside the Interactive Luau Console with sandbox limits and
/// live vault API access, capturing logs, return values, timing, and mutated paths.
#[tauri::command]
pub async fn ext_vm_eval_console<R: Runtime>(
    app: AppHandle<R>,
    code: String,
    extension_id: Option<String>,
) -> Result<ExtConsoleResultDto, String> {
    let app_for_work = app.clone();
    let (vault_root, mut result) = tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app_for_work.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::EvalConsole {
            notebook: notebook.clone(),
            locale: Some(ctx.locale),
            enabled_map: Some(ctx.enabled_map),
            code,
            extension_id,
            reply: tx,
        })?;
        let res = rx
            .recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())??;
        Ok::<_, String>((notebook.root, res))
    })
    .await
    .map_err(|e| format!("ext_vm_eval_console worker failed: {e}"))??;

    refresh_backend_if_mutated(&app, vault_root, &result.mutated_paths).await;
    let app_actions = if result.ok {
        std::mem::take(&mut result.app_actions)
    } else {
        Vec::new()
    };
    if !app_actions.is_empty() {
        let app_for_actions = app.clone();
        let applied = tauri::async_runtime::spawn_blocking(move || {
            apply_pending_app_actions(&app_for_actions, app_actions)
        })
        .await
        .map_err(|e| format!("failed to apply brulion.app actions: {e}"))?;
        if let Err(err) = applied {
            result.ok = false;
            result.status = "error".to_owned();
            result.error = Some(err);
        }
    }
    Ok(result)
}

/// Evaluates an extension macro (`{{ext:id/name args}}`) inside the native Luau / WASM VM.
#[tauri::command]
pub async fn ext_vm_eval_macro<R: Runtime>(
    app: AppHandle<R>,
    extension_id: String,
    macro_name: String,
    arguments: Option<String>,
    page_path: Option<String>,
) -> Result<ExtMacroEvalResultDto, String> {
    let app_for_work = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app_for_work.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::EvalMacro {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            extension_id,
            macro_name,
            arguments: arguments.unwrap_or_default(),
            page_path,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_eval_macro worker failed: {e}"))?
}

/// Resumes or cancels a suspended native Luau / WASM extension question (`brulion.ask`, `choose`, `form`).
#[tauri::command]
pub async fn ext_vm_answer_question<R: Runtime>(
    app: AppHandle<R>,
    call_id: i64,
    is_wasm: Option<bool>,
    cancelled: Option<bool>,
    answer: Option<JsonValue>,
) -> Result<ExtCommandResultDto, String> {
    let done = call_extension(&app, MODEL_TIME, move |ctx, notebook, reply| {
        WorkerCommand::AnswerQuestion {
            notebook,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            call_id,
            is_wasm: is_wasm.unwrap_or(false),
            cancelled: cancelled.unwrap_or(false),
            answer,
            reply,
        }
    })
    .await?;
    command_result(done)
}

/// Takes an extension loaded for this run (`brulion-cli app load`) out again, by the id of its
/// row in `ext_vm_list`: the page or built-in it shadowed runs again. `false` when there is none.
#[tauri::command]
pub async fn ext_vm_unload_live<R: Runtime>(app: AppHandle<R>, id: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let (unloaded, overlay) = app
            .state::<ExtensionsVmRuntime>()
            .unload_live_blocking(&notebook, ctx.dark, &id)?;
        push_host_overlay_to_backend(&app, Some(overlay));
        Ok(unloaded.unloaded)
    })
    .await
    .map_err(|e| format!("ext_vm_unload_live worker failed: {e}"))?
}

fn search_exercises_if_enabled(
    enabled_map: &EnabledMap,
    query: Option<&str>,
    muscle_group: Option<&str>,
    locale: Option<&str>,
    limit: Option<usize>,
) -> Result<GymExercisesResult, String> {
    if !builtin_enabled(enabled_map, "silownia") {
        return Err("Extension \"silownia\" is switched off on this device.".to_owned());
    }
    Ok(search_exercises(query, muscle_group, locale, limit))
}

/// Lists active persistent extension timers for the open notebook.
#[tauri::command]
pub async fn ext_vm_list_timers<R: Runtime>(
    app: AppHandle<R>,
) -> Result<ExtTimersEventDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let Some(notebook) = ctx.notebook else {
            return Ok(ExtTimersEventDto::default());
        };
        let (tx, rx) = mpsc::channel();
        app.state::<ExtensionsVmRuntime>()
            .send(WorkerCommand::ListTimers {
                notebook,
                locale: ctx.locale,
                enabled_map: ctx.enabled_map,
                reply: tx,
            })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_list_timers worker failed: {e}"))?
}

/// Stops an active extension timer by its UI id (`ext:<extId>` or `ext:<extId>:<timerId>`).
#[tauri::command]
pub async fn ext_vm_stop_timer<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<ExtTimersEventDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, None)?;
        let notebook = ctx
            .notebook
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let (tx, rx) = mpsc::channel();
        app.state::<ExtensionsVmRuntime>()
            .send(WorkerCommand::StopTimer {
                notebook,
                locale: ctx.locale,
                enabled_map: ctx.enabled_map,
                id,
                reply: tx,
            })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_stop_timer worker failed: {e}"))?
}

/// Searches the offline bundled Gym Log exercise catalog (`exercises.json` + localized PL/EN
/// instructions) when the built-in `silownia` extension is enabled: `brulion-app-shell`'s
/// `gym.exercises` search behind the extension's switch.
#[tauri::command]
pub async fn ext_vm_exercises_search<R: Runtime>(
    app: AppHandle<R>,
    query: Option<String>,
    muscle_group: Option<String>,
    locale: Option<String>,
    limit: Option<usize>,
) -> Result<GymExercisesResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, locale.as_deref())?;
        search_exercises_if_enabled(
            &ctx.enabled_map,
            query.as_deref(),
            muscle_group.as_deref(),
            locale.as_deref(),
            limit,
        )
    })
    .await
    .map_err(|e| format!("ext_vm_exercises_search worker failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Unit & Integration Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    /// As `brulion-app-shell` reads the file: an entry that is not understood approves nothing and
    /// does not take the others with it.
    #[test]
    fn an_approval_that_is_not_understood_leaves_the_others() {
        let raw = json!({ "approvals": {
            "Wtyczki/Żółw.md": { "hash": "abc", "source": "x", "approvedAtMs": "wczoraj" },
            "Wtyczki/Duży.md": { "hash": "def", "source": "" },
            "Wtyczki/Zły.md": { "hash": 5, "source": "x" },
            "Wtyczki/Zły kod.md": { "hash": "abc", "source": 5 },
            "Wtyczki/Bez kodu.md": { "hash": "abc" },
            "Wtyczki/Pusty.md": { "hash": "", "source": "x" },
            "Wtyczki/Inny.md": "abc",
        } });
        let approved = parse_approvals(raw.to_string().as_bytes());
        assert_eq!(
            approved.into_iter().collect::<Vec<_>>(),
            [
                // Its code had no room in the file (`MAX_APPROVED_SOURCES` in the shell).
                ("Wtyczki/Duży.md".to_owned(), "def".to_owned()),
                ("Wtyczki/Żółw.md".to_owned(), "abc".to_owned()),
            ]
        );
        assert!(parse_approvals(b"{ \"approvals\": {").is_empty());
    }

    /// The list of extensions names the built-ins as the rest of the interface does
    /// (`brulion-app-shell`'s `builtin_extension_title`), and the German flashcards are
    /// "Lernkarten" in their description too.
    #[test]
    fn builtin_names_come_from_the_shell_registry() {
        for (locale, lang) in [
            ("pl", UiLanguage::Pl),
            ("en", UiLanguage::En),
            ("de", UiLanguage::De),
        ] {
            let list = list_without_vault(locale, &EnabledMap::new());
            for id in ["silownia", "asystent", "nawyki", "fiszki"] {
                let ext = list
                    .extensions
                    .iter()
                    .find(|e| e.id == id)
                    .unwrap_or_else(|| panic!("{id} ({locale})"));
                assert_eq!(
                    ext.name,
                    builtin_extension_title(id, lang),
                    "{id} ({locale})"
                );
                assert!(!ext.description.trim().is_empty(), "{id} ({locale})");
                assert!(
                    !format!("{} {}", ext.name, ext.description).contains("Karteikarte"),
                    "{id} ({locale}): {} — {}",
                    ext.name,
                    ext.description
                );
            }
        }
        let german = list_without_vault("de", &EnabledMap::new());
        let cards = german
            .extensions
            .iter()
            .find(|e| e.id == "fiszki")
            .expect("fiszki");
        assert_eq!(cards.name, "Lernkarten");
        assert!(
            cards.description.contains("Lernkarten"),
            "{}",
            cards.description
        );
    }

    /// Records the approval `extensions.approveVersion` writes for the file as it is now.
    pub(crate) fn approve(root: &Path, rel: &str) {
        let text = fs::read_to_string(root.join(rel)).expect("read file to approve");
        let file = root.join(EXT_APPROVALS_REL);
        let mut doc: JsonValue = fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_else(|| json!({ "approvals": {} }));
        doc["approvals"][rel] = json!({
            "hash": source_fingerprint(&text),
            "source": text,
            "permissions": [],
            "approvedAtMs": 0,
        });
        fs::create_dir_all(file.parent().expect("approvals folder")).expect("create .brulion");
        fs::write(
            &file,
            serde_json::to_vec_pretty(&doc).expect("encode approvals"),
        )
        .expect("write approvals");
    }

    fn switches(entries: &[(&str, bool)]) -> EnabledMap {
        entries
            .iter()
            .map(|(id, on)| ((*id).to_owned(), *on))
            .collect()
    }

    fn listed<'a>(list: &'a ExtVmListDto, id: &str) -> &'a ExtensionRuntimeDto {
        list.extensions
            .iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("{id} is not listed: {:?}", list.extensions))
    }

    fn is_loaded(session: &VmSession, id: &str) -> bool {
        session.engine.is_loaded(id) || session.wasm_engine.is_loaded(id)
    }

    fn hello_wasm_note() -> String {
        let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
        let wasm_bytes = fs::read(&wasm_path).expect("example_hello.wasm fixture");
        brulion_wasm_plugins::pack_wasm_plugin_note(
            &wasm_bytes,
            &brulion_wasm_plugins::PackPluginOptions {
                title: "Hello".into(),
                description: "Special-folder WASM note".into(),
                permissions: vec!["write".into()],
                overrides: String::new(),
                gzip: true,
                companion_file: None,
                ui_lang: "en".into(),
            },
        )
        .expect("pack wasm plugin note")
    }

    fn find_button_by_action<'a>(node: &'a ExtNodeDto, target: &str) -> Option<&'a JsonValue> {
        match node {
            ExtNodeDto::Button {
                action_id, payload, ..
            } if action_id == target => Some(payload),
            ExtNodeDto::Stack { children }
            | ExtNodeDto::Card { children }
            | ExtNodeDto::Row { children, .. }
            | ExtNodeDto::Grid { children, .. } => {
                for child in children {
                    if let Some(found) = find_button_by_action(child, target) {
                        return Some(found);
                    }
                }
                None
            }
            ExtNodeDto::Header { button, .. } => button
                .as_deref()
                .and_then(|b| find_button_by_action(b, target)),
            _ => None,
        }
    }

    #[test]
    fn engine_loads_builtin_extensions_including_silownia() {
        let dir = tempdir().expect("temp vault");
        fs::write(
            dir.path().join("Custom Hello.md"),
            "---\ntags: [extension]\ndescription: Custom test view\n---\n\n```luau\nbrulion.view(\"hello\", function()\n  return brulion.ui.column({\n    brulion.ui.heading(\"Hello Custom\"),\n    brulion.ui.text(\"From vault page\"),\n  })\nend)\n```\n",
        )
        .expect("write user extension page");
        approve(dir.path(), "Custom Hello.md");

        let mut session = VmSession::open_with(
            &dir.path().to_string_lossy(),
            "pl",
            switches(&[("page:Custom Hello.md", true)]),
        )
        .expect("open VM session");
        let list = session.list_dto();
        assert!(list.available);
        assert!(list.active_vault_path.is_some());
        assert!(
            !list.extensions.iter().any(|e| e.id == CONSOLE_EXT_ID),
            "internal console extension must stay hidden"
        );

        for builtin_id in ["silownia", "nawyki", "fiszki", "asystent"] {
            let ext = list
                .extensions
                .iter()
                .find(|e| e.id == builtin_id)
                .unwrap_or_else(|| panic!("missing builtin {builtin_id}"));
            assert!(ext.builtin, "{builtin_id} should be builtin");
            assert!(
                ext.errors.is_empty(),
                "{builtin_id} had load errors: {:?}",
                ext.errors
            );
        }

        let gym = list
            .extensions
            .iter()
            .find(|e| e.id == "silownia")
            .expect("silownia present");
        assert!(
            gym.views.iter().any(|v| v.id == "today"),
            "silownia should expose today view"
        );
        assert!(
            gym.views.iter().any(|v| v.id == "catalog"),
            "silownia should expose catalog view"
        );

        let custom = listed(&list, "page:Custom Hello.md");
        assert!(!custom.builtin);
        assert!(custom.enabled);
        assert!(custom.errors.is_empty(), "{:?}", custom.errors);
        // By its id in the list, and by the short id a macro names it by.
        for id in ["page:Custom Hello.md", "custom-hello"] {
            let rendered = session.render_view(id, Some("hello"), None);
            assert!(rendered.error.is_none(), "{id}: {:?}", rendered.error);
            assert_eq!(rendered.title, "Hello Custom");
        }
    }

    #[test]
    fn console_eval_runs_luau_in_sandbox_and_blocks_unsafe_globals() {
        let dir = tempdir().expect("temp vault");
        fs::write(dir.path().join("Note One.md"), "# Note One\nHello world\n").expect("write note");

        let mut session =
            VmSession::open(&dir.path().to_string_lossy(), "en").expect("open VM session");

        let math_res = session.eval_console("print('hi from luau')\nreturn 6 * 7", None);
        assert!(math_res.ok, "{:?}", math_res.error);
        assert_eq!(math_res.output, "42");
        assert_eq!(math_res.value, serde_json::json!(42));
        assert!(
            math_res.logs.iter().any(|l| l.contains("hi from luau")),
            "logs: {:?}",
            math_res.logs
        );

        let pages_res = session.eval_console("return #brulion.pages()", None);
        assert!(pages_res.ok, "{:?}", pages_res.error);
        assert_eq!(pages_res.value, serde_json::json!(1));

        let sandbox_res = session.eval_console(
            "return { io = io == nil, loadstring = loadstring == nil, dofile = dofile == nil, load = load == nil, req = require == nil, os_exec = (os and os.execute) == nil, os_getenv = (os and os.getenv) == nil, os_remove = (os and os.remove) == nil, string_dump = (string and string.dump) == nil }",
            None,
        );
        assert!(sandbox_res.ok, "{:?}", sandbox_res.error);
        for key in [
            "io",
            "loadstring",
            "dofile",
            "load",
            "req",
            "os_exec",
            "os_getenv",
            "os_remove",
            "string_dump",
        ] {
            assert_eq!(
                sandbox_res.value.get(key),
                Some(&JsonValue::Bool(true)),
                "sandbox global check failed for {key}: {:?}",
                sandbox_res.value
            );
        }

        let readonly_res = session.eval_console("string.rep = nil", None);
        assert!(
            !readonly_res.ok,
            "expected read-only sandbox violation when mutating string library"
        );
    }

    #[test]
    fn gym_log_render_view_and_exercise_search_work_on_temp_vault() {
        let dir = tempdir().expect("temp vault");
        let mut session =
            VmSession::open(&dir.path().to_string_lossy(), "pl").expect("open VM session");

        let today_res = session.eval_console("brulion.today()", None);
        assert!(today_res.ok, "{:?}", today_res.error);
        let today = today_res.output.trim().to_owned();
        assert_eq!(today.len(), 10, "expected YYYY-MM-DD, got {today}");

        fs::create_dir_all(dir.path().join("journals")).expect("create journals dir");
        let journal_rel = format!("journals/{today}.md");
        fs::write(
            dir.path().join(&journal_rel),
            "- Trening A #trening\n  - [ ] [[Przysiad]] 100 kg 3×5\n",
        )
        .expect("write today workout");
        session.sync_from_disk();

        let rendered = session.render_view("silownia", Some("today"), None);
        assert!(rendered.error.is_none(), "{:?}", rendered.error);
        assert_eq!(rendered.view_id, "today");
        let add_set_payload = find_button_by_action(&rendered.root, "addSet")
            .expect("today workout view should include addSet button")
            .clone();

        let action_res = session.dispatch_action(
            "silownia",
            Some("today"),
            "addSet",
            Some(&add_set_payload),
            None,
        );
        assert!(action_res.ok, "{:?}", action_res.error);
        assert!(
            action_res.mutated_paths.iter().any(|p| p == &journal_rel),
            "expected {journal_rel} in mutated_paths: {:?}",
            action_res.mutated_paths
        );
        let updated = fs::read_to_string(dir.path().join(&journal_rel)).expect("read updated note");
        assert!(
            updated.contains("4×5"),
            "expected updated workout to have 4 sets: {updated}"
        );

        let pl_search =
            search_exercises(Some("przysiad"), Some("quadriceps"), Some("pl"), Some(10));
        assert!(pl_search.total >= 1);
        assert!(!pl_search.muscles.is_empty());
        let squat_pl = pl_search
            .items
            .iter()
            .find(|item| item.id == "back-squat")
            .expect("back-squat found in Polish search");
        assert!(!squat_pl.instructions.is_empty());

        let en_search = search_exercises(Some("bench press"), Some("chest"), Some("en"), Some(10));
        assert!(en_search.total >= 1);
        let bench_en = en_search.items.first().expect("bench press result present");
        assert!(!bench_en.instructions.is_empty());
    }

    /// The notebook's device state as `AppShell` keeps it in the app's data folder
    /// (`<app data>/vaults/<id>/store.json`), read straight from the disk.
    fn stored_device_state(notebook: &VmNotebook) -> JsonValue {
        let file = Path::new(&notebook.device_state).join("store.json");
        let bytes = fs::read(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        serde_json::from_slice(&bytes).expect("store.json is JSON")
    }

    /// The gym's own reading of its settings: the weight unit its `weights` command shows in.
    fn gym_weights(session: &mut VmSession) -> JsonValue {
        let res = session.run_command("silownia", "weights", None);
        assert!(res.ok, "{:?}", res.error);
        res.value
    }

    fn set_gym_setting(backend: &mut AppBackend, key: &str, value: JsonValue) {
        backend
            .dispatch(
                "extensions.setSetting",
                json!({ "extensionId": "silownia", "key": key, "value": value }),
            )
            .unwrap_or_else(|e| panic!("extensions.setSetting {key}: {e:?}"));
    }

    fn gym_setting_in_shell(backend: &mut AppBackend, key: &str) -> JsonValue {
        let res = backend
            .dispatch(
                "extensions.getSettings",
                json!({ "extensionId": "silownia" }),
            )
            .expect("extensions.getSettings");
        res["rows"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["key"] == key))
            .map(|row| row["value"].clone())
            .unwrap_or_else(|| panic!("no row {key}: {res}"))
    }

    /// The desktop VM runs the extensions on the device state `AppShell` keeps for the notebook:
    /// what the settings dialog saves is what a plugin reads — also when the VM was already open —
    /// and what a plugin saves with `brulion.setSetting` is on disk at once, next to the keys
    /// the shell keeps there.
    #[test]
    fn vm_reads_and_saves_extension_settings_in_the_shells_device_state() {
        let base = tempdir().expect("temp dir");
        let vault = base.path().join("zażółć notatnik");
        fs::create_dir_all(vault.join("journals")).expect("notebook");
        fs::write(
            vault.join("journals").join("2026-12-01.md"),
            "- 80 kg #waga ąćęłńóśźż\n",
        )
        .expect("weigh-in");
        let app_data = base.path().join("dane aplikacji ąę");
        let app_data_str = app_data.to_string_lossy().replace('\\', "/");
        let mut backend = AppBackend::with_persisted_and_legacy(
            None,
            crate::paths::PersistedVaultState::default(),
            Some(vault.clone()),
            Some(base.path().join("docs")),
            None,
            Some(brulion_app_shell::DeviceStateConfig::in_app_data(
                app_data_str.clone(),
            )),
        );
        let notebook = VmNotebook::of_backend(&backend).expect("the notebook is open");
        assert_eq!(
            Some(notebook.device_state.as_str()),
            backend.device_state_dir()
        );
        assert!(
            notebook
                .device_state
                .starts_with(&format!("{app_data_str}/vaults/")),
            "{notebook:?}"
        );

        // Saved in the settings dialog before the VM opens the notebook.
        set_gym_setting(&mut backend, "unit", json!("lb"));
        set_gym_setting(&mut backend, "rest", json!(90));
        let shared = SharedVmState::default();
        let mut slot: Option<VmSession> = None;
        let request = |slot: &mut Option<VmSession>| -> JsonValue {
            let session =
                ensure_session(slot, &notebook, Some("pl"), None, &shared).expect("session");
            gym_weights(session)
        };
        let weights = request(&mut slot);
        assert_eq!(weights["unit"], "lb", "{weights}");
        let latest = weights["latest"].as_f64().expect("latest weigh-in");
        assert!((latest - 176.37).abs() < 0.01, "80 kg in lb: {weights}");

        // Changed in the dialog while the VM holds the notebook open: the next request reads it.
        set_gym_setting(&mut backend, "unit", json!("kg"));
        assert_eq!(request(&mut slot)["unit"], "kg");
        set_gym_setting(&mut backend, "unit", json!("lb"));
        assert_eq!(request(&mut slot)["unit"], "lb");

        // A plugin's own `brulion.setSetting` is on disk at once, the shell's keys kept.
        let session = slot.as_mut().expect("open session");
        let saved = session.eval_console(r#"brulion.setSetting("ulubione", "zażółć")"#, None);
        assert!(saved.ok, "{:?}", saved.error);
        let stored = stored_device_state(&notebook);
        assert_eq!(
            stored[format!("extensions/settings/{CONSOLE_EXT_ID}")],
            json!({ "ulubione": "zażółć" }),
            "{stored}"
        );
        assert_eq!(
            stored["extensions/settings/silownia"],
            json!({ "unit": "lb", "rest": 90 }),
            "{stored}"
        );
        assert_eq!(gym_setting_in_shell(&mut backend, "rest"), json!(90));
        // The shell saving after it keeps the plugin's key too.
        set_gym_setting(&mut backend, "rest", json!(105));
        let stored = stored_device_state(&notebook);
        assert_eq!(
            stored[format!("extensions/settings/{CONSOLE_EXT_ID}")],
            json!({ "ulubione": "zażółć" }),
            "{stored}"
        );

        // The next VM (the app started again) reads what the plugin saved.
        drop(slot.take());
        let session =
            ensure_session(&mut slot, &notebook, Some("pl"), None, &shared).expect("session");
        let read = session.eval_console(r#"return brulion.setting("ulubione")"#, None);
        assert!(read.ok, "{:?}", read.error);
        assert_eq!(read.value, json!("zażółć"));
        assert_eq!(gym_weights(session)["unit"], "lb");
    }

    /// A notebook without its device state folder is not opened on a store of the VM's own.
    #[test]
    fn vm_refuses_a_notebook_without_its_device_state() {
        let dir = tempdir().expect("temp vault");
        let root = normalize_root_str(&dir.path().to_string_lossy());
        for device_state in ["", "  ", "relative/state"] {
            let notebook = VmNotebook {
                root: root.clone(),
                device_state: device_state.to_owned(),
            };
            let opened = VmSession::open_notebook_with(&notebook, "pl", EnabledMap::new());
            let error = opened.err().expect("refused");
            assert!(error.contains("no device state folder"), "{error}");
        }
    }

    #[test]
    fn exercises_search_carries_free_exercise_db_pictures() {
        let found = search_exercises(Some("przysiad ze sztangą"), None, Some("pl"), Some(5));
        let squat = found
            .items
            .iter()
            .find(|item| item.id == "back-squat")
            .expect("back-squat found");
        assert_eq!(squat.pictures.len(), 2, "{:?}", squat.pictures);
        assert!(
            squat.pictures[0]
                .starts_with("https://raw.githubusercontent.com/yuhonas/free-exercise-db/")
        );
        assert!(squat.pictures[0].ends_with("/Barbell_Squat/0.jpg"));
        assert!(squat.pictures[1].ends_with("/Barbell_Squat/1.jpg"));
        // On the wire, camelCase; an exercise without frames leaves the key out.
        let wire = serde_json::to_value(squat).expect("serialize item");
        assert_eq!(wire["pictures"][1], json!(squat.pictures[1]));
        let swing = search_exercises(Some("kettlebell-swing"), None, Some("en"), Some(5));
        let swing = swing
            .items
            .iter()
            .find(|item| item.id == "kettlebell-swing")
            .expect("kettlebell-swing found");
        assert!(swing.pictures.is_empty());
        assert!(
            serde_json::to_value(swing)
                .unwrap()
                .get("pictures")
                .is_none()
        );
    }

    #[test]
    fn special_folder_wasm_plugin_note_loads_renders_and_runs_in_tauri_vm() {
        let dir = tempdir().expect("temp vault");
        fs::write(dir.path().join("Alpha.md"), "# Alpha\nHello\n").expect("write note");

        let note_md = hello_wasm_note();

        fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
        fs::write(dir.path().join("Plugins/Hello.md"), note_md).expect("write wasm note");
        approve(dir.path(), "Plugins/Hello.md");

        let mut session = VmSession::open_with(
            &dir.path().to_string_lossy(),
            "en",
            switches(&[("wasm:Plugins/Hello.md", true)]),
        )
        .expect("open VM session");
        let list = session.list_dto();
        assert!(list.vm_version.contains("wasmi"));

        let hello_ext = listed(&list, "wasm:Plugins/Hello.md");
        assert!(!hello_ext.builtin);
        assert!(hello_ext.enabled);
        assert!(hello_ext.errors.is_empty(), "{:?}", hello_ext.errors);
        assert!(hello_ext.commands.iter().any(|c| c.id == "hello"));
        assert!(hello_ext.views.iter().any(|v| v.id == "summary"));

        let cmd = session.run_command("wasm:Plugins/Hello.md", "hello", None);
        assert!(cmd.ok, "{:?}", cmd.error);
        assert!(
            cmd.output.contains("Hello from WASM!"),
            "unexpected output: {}",
            cmd.output
        );

        let view = session.render_view("wasm:Plugins/Hello.md", Some("summary"), None);
        assert!(view.error.is_none(), "{:?}", view.error);
        let inc_payload = find_button_by_action(&view.root, "increment")
            .expect("summary view should have increment button")
            .clone();
        let act = session.dispatch_action(
            "wasm:Plugins/Hello.md",
            Some("summary"),
            "increment",
            Some(&inc_payload),
            None,
        );
        assert!(act.ok, "{:?}", act.error);
    }

    /// `{{ext:nawyki/seria …}}` in a note: the habits are a WebAssembly plugin, whose budget is
    /// counted in instructions, not in milliseconds.
    #[test]
    fn a_macro_of_a_builtin_plugin_shows_its_text() {
        let dir = tempdir().expect("temp vault");
        fs::write(
            dir.path().join("Nawyki.md"),
            "- Czytanie książek\n  habit:: codziennie\n",
        )
        .expect("write habits");
        fs::create_dir_all(dir.path().join("journals")).expect("create journals dir");
        // The day not done yet breaks no streak: three days also when midnight passes meanwhile.
        let today = jiff::tz::TimeZone::system()
            .to_datetime(jiff::Timestamp::now())
            .date();
        for day in today.series(-jiff::Span::new().days(1)).take(3) {
            let check = "- [x] Czytanie książek #nawyk\n";
            fs::write(dir.path().join(format!("journals/{day}.md")), check).expect("write journal");
        }

        let mut session =
            VmSession::open(&dir.path().to_string_lossy(), "pl").expect("open VM session");
        assert!(session.wasm_engine.is_loaded("nawyki"));
        let shown = session.eval_macro("nawyki", "seria", "Czytanie książek", Some("Dom.md"));
        assert!(shown.ok, "{:?}", shown.error);
        assert!(shown.text.starts_with("Seria: 3 dni"), "{}", shown.text);
    }

    const PAGE: &str = "Licznik słów.md";
    const PAGE_ID: &str = "page:Licznik słów.md";
    const WASM_ID: &str = "wasm:Plugins/Hello.md";
    const FILE: &str = "skrypty/narzędzie.luau";
    const FILE_ID: &str = "file:skrypty/narzędzie.luau";

    fn page_source(marker: &str) -> String {
        format!(
            "---\ntags: [extension]\n---\n\n```luau\nprint(\"{marker}\")\nbrulion.view(\"main\", function()\n  return brulion.ui.column({{ brulion.ui.heading(\"Licznik słów\") }})\nend)\n```\n"
        )
    }

    /// A notebook with one extension of each kind that is not built in.
    fn vault_with_user_code() -> tempfile::TempDir {
        let dir = tempdir().expect("temp vault");
        fs::write(dir.path().join(PAGE), page_source("TOP-LEVEL-RAN strona")).expect("page");
        fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
        fs::write(dir.path().join("Plugins/Hello.md"), hello_wasm_note()).expect("wasm note");
        fs::create_dir_all(dir.path().join("skrypty")).expect("create skrypty dir");
        fs::write(
            dir.path().join(FILE),
            "print(\"TOP-LEVEL-RAN plik\")\nbrulion.command(\"powitaj\", function() return \"cześć\" end)\n",
        )
        .expect("luau file");
        dir
    }

    fn logged(session: &VmSession, marker: &str) -> bool {
        session
            .capture
            .borrow()
            .logs
            .iter()
            .any(|line| line.contains(marker))
    }

    /// Every way into an extension's code, each refused with `reason` in its error.
    fn assert_every_call_refused(session: &mut VmSession, id: &str, reason: &str) {
        let view = session.render_view(id, None, None);
        let err = view.error.unwrap_or_default();
        assert!(err.contains(reason), "render_view({id}): {err}");
        assert!(
            matches!(view.root, ExtNodeDto::Alert { .. }),
            "{:?}",
            view.root
        );

        let cmd = session.run_command(id, "hello", None);
        assert!(!cmd.ok);
        let err = cmd.error.unwrap_or_default();
        assert!(err.contains(reason), "run_command({id}): {err}");

        let act = session.dispatch_action(id, None, "increment", None, None);
        assert!(!act.ok);
        let err = act.error.unwrap_or_default();
        assert!(err.contains(reason), "dispatch_action({id}): {err}");
        assert!(act.mutated_paths.is_empty());

        let eval = session.eval_console("return 1", Some(id));
        assert!(!eval.ok);
        let err = eval.error.unwrap_or_default();
        assert!(err.contains(reason), "eval_console({id}): {err}");

        let mac = session.eval_macro(id, "count", "", None);
        assert!(!mac.ok);
        let err = mac.error.unwrap_or_default();
        assert!(err.contains(reason), "eval_macro({id}): {err}");
    }

    #[test]
    fn notebook_code_that_is_switched_off_or_not_approved_is_listed_but_never_run() {
        let dir = vault_with_user_code();
        let root = dir.path().to_string_lossy().into_owned();

        // 1. Nothing switched on (the default for code from the notebook): listed, not run.
        let mut session = VmSession::open(&root, "pl").expect("open VM session");
        let list = session.list_dto();
        for id in [PAGE_ID, WASM_ID, FILE_ID] {
            let ext = listed(&list, id);
            assert!(!ext.builtin);
            assert!(!ext.enabled, "{id} must be off by default");
            assert_eq!(ext.state, "off");
            assert!(ext.commands.is_empty() && ext.views.is_empty(), "{ext:?}");
            assert!(!is_loaded(&session, id), "{id} must not be loaded");
            assert_eq!(list.extensions.iter().filter(|e| e.id == id).count(), 1);
        }
        assert_eq!(listed(&list, PAGE_ID).path.as_deref(), Some(PAGE));
        assert!(
            !logged(&session, "TOP-LEVEL-RAN"),
            "no top level may have run"
        );
        for id in [
            PAGE_ID,
            WASM_ID,
            FILE_ID,
            "licznik-slow",
            "hello",
            "narzedzie",
        ] {
            assert_every_call_refused(&mut session, id, "switched off");
        }
        // The four built-ins run as before.
        for id in ["silownia", "nawyki", "fiszki", "asystent"] {
            assert!(listed(&list, id).enabled, "{id}");
            assert!(is_loaded(&session, id), "{id}");
        }

        // 2. Switched on, but no approval on this device: still not run.
        session.set_enabled_map(&switches(&[
            (PAGE_ID, true),
            (WASM_ID, true),
            (FILE_ID, true),
        ]));
        let list = session.list_dto();
        for id in [PAGE_ID, WASM_ID, FILE_ID] {
            let ext = listed(&list, id);
            assert!(!ext.enabled, "{id} must not count as running");
            assert_eq!(ext.state, "approval");
            assert!(
                ext.errors.iter().any(|e| e.contains("requires approval")),
                "{:?}",
                ext.errors
            );
            assert!(!is_loaded(&session, id), "{id} must not be loaded");
        }
        assert!(!logged(&session, "TOP-LEVEL-RAN"));
        for id in [PAGE_ID, WASM_ID, FILE_ID, "licznik-slow", "hello"] {
            assert_every_call_refused(&mut session, id, "requires approval");
        }

        // An approvals file that cannot be read approves nothing.
        fs::create_dir_all(dir.path().join(".brulion")).expect("create .brulion");
        fs::write(dir.path().join(EXT_APPROVALS_REL), "{ not json").expect("broken approvals");
        session.sync_and_refresh();
        assert!(!is_loaded(&session, PAGE_ID) && !is_loaded(&session, WASM_ID));
        fs::remove_file(dir.path().join(EXT_APPROVALS_REL)).expect("remove broken approvals");

        // 3. Approved: now, and only now, the code runs.
        for rel in [PAGE, "Plugins/Hello.md", FILE] {
            approve(dir.path(), rel);
        }
        session.sync_and_refresh();
        assert!(logged(&session, "TOP-LEVEL-RAN strona"));
        assert!(logged(&session, "TOP-LEVEL-RAN plik"));
        let list = session.list_dto();
        for id in [PAGE_ID, WASM_ID, FILE_ID] {
            let ext = listed(&list, id);
            assert!(ext.enabled, "{id}: {ext:?}");
            assert_eq!(ext.state, "running");
            assert!(ext.errors.is_empty(), "{:?}", ext.errors);
            assert!(is_loaded(&session, id));
        }
        assert!(
            listed(&list, WASM_ID)
                .commands
                .iter()
                .any(|c| c.id == "hello")
        );
        assert!(listed(&list, PAGE_ID).views.iter().any(|v| v.id == "main"));
        let view = session.render_view(PAGE_ID, Some("main"), None);
        assert!(view.error.is_none(), "{:?}", view.error);
        assert_eq!(view.extension_id, PAGE_ID);
        let cmd = session.run_command("hello", "hello", None);
        assert!(cmd.ok, "{:?}", cmd.error);
        let cmd = session.run_command(FILE_ID, "powitaj", None);
        assert!(cmd.ok, "{:?}", cmd.error);
        assert_eq!(cmd.output, "cześć");

        // 4. The page changes (a sync brings another version): the approval no longer covers
        //    it, so the old code is unloaded and the new one never starts.
        fs::write(
            dir.path().join(PAGE),
            page_source("TOP-LEVEL-RAN podmieniona"),
        )
        .expect("page");
        session.sync_and_refresh();
        assert!(!is_loaded(&session, PAGE_ID));
        assert!(!logged(&session, "TOP-LEVEL-RAN podmieniona"));
        assert_eq!(listed(&session.list_dto(), PAGE_ID).state, "approval");
        assert_every_call_refused(&mut session, PAGE_ID, "requires approval");
        assert!(is_loaded(&session, WASM_ID), "the others stay as they were");

        // 5. Switched off again: unloaded at once.
        session.set_enabled_map(&switches(&[
            (PAGE_ID, true),
            (WASM_ID, false),
            (FILE_ID, true),
        ]));
        assert!(!is_loaded(&session, WASM_ID));
        assert_every_call_refused(&mut session, WASM_ID, "switched off");
        assert!(is_loaded(&session, FILE_ID));
    }

    #[test]
    fn switched_off_builtin_is_unloaded_and_refuses_every_call() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let mut session = VmSession::open_with(&root, "en", switches(&[("silownia", false)]))
            .expect("open VM session");

        let list = session.list_dto();
        let gym = listed(&list, "silownia");
        assert!(gym.builtin);
        assert!(!gym.enabled);
        assert_eq!(gym.state, "off");
        assert!(gym.views.is_empty() && gym.commands.is_empty());
        assert!(!is_loaded(&session, "silownia"));
        for id in ["silownia", "gym", "ext-gym"] {
            assert_every_call_refused(&mut session, id, "switched off");
        }
        let view = session.render_view("silownia", Some("today"), None);
        assert!(view.error.is_some());
        // The others are not touched by it.
        assert!(listed(&list, "nawyki").enabled);
        assert!(is_loaded(&session, "nawyki"));

        // On: it loads and renders.
        session.set_enabled_map(&EnabledMap::new());
        assert!(is_loaded(&session, "silownia"));
        let view = session.render_view("silownia", Some("today"), None);
        assert!(view.error.is_none(), "{:?}", view.error);

        // Off again while the session lives: unloaded, not kept running.
        session.set_enabled_map(&switches(&[("silownia", false)]));
        assert!(!is_loaded(&session, "silownia"));
        assert_every_call_refused(&mut session, "silownia", "switched off");
        assert!(!listed(&session.list_dto(), "silownia").enabled);
    }

    #[test]
    fn ids_are_those_of_extensions_list_and_its_switches_reach_wasm_plugins() {
        let dir = tempdir().expect("temp dir");
        let vault_dir = dir.path().join("vault");
        fs::create_dir_all(vault_dir.join("Plugins")).expect("create vault");
        fs::write(vault_dir.join(PAGE), page_source("strona")).expect("page");
        fs::write(vault_dir.join("Plugins/Hello.md"), hello_wasm_note()).expect("wasm note");

        // The app's own shell: its list, its switches, its approvals.
        let mut backend = AppBackend::with_paths(
            Some(dir.path().join("config").join("shell-state.json")),
            Some(vault_dir),
            None,
        );
        let root = backend
            .active_vault_path()
            .expect("the vault is open")
            .to_owned();
        let shell_ids = |backend: &mut AppBackend| -> Vec<String> {
            enabled_map_of(backend).into_keys().collect()
        };
        let ids = shell_ids(&mut backend);
        assert!(ids.iter().any(|id| id == PAGE_ID), "{ids:?}");
        assert!(ids.iter().any(|id| id == WASM_ID), "{ids:?}");

        let mut session = VmSession::open_with(&root, "en", enabled_map_of(&mut backend))
            .expect("open VM session");
        let list = session.list_dto();
        // Every extension the shell lists is in the VM's list under the same id, once; the VM
        // adds none under an id of its own making.
        for id in &ids {
            assert_eq!(
                list.extensions.iter().filter(|e| e.id == *id).count(),
                1,
                "{id} in {:?}",
                list.extensions.iter().map(|e| &e.id).collect::<Vec<_>>()
            );
        }
        for ext in &list.extensions {
            assert!(
                ids.contains(&ext.id),
                "{} is unknown to extensions.list",
                ext.id
            );
        }
        assert!(!listed(&list, WASM_ID).enabled);
        assert!(!is_loaded(&session, WASM_ID));

        // Switched on and approved through the shell: the VM takes both as they are.
        backend
            .dispatch(
                "extensions.toggle",
                json!({ "id": WASM_ID, "enabled": true }),
            )
            .expect("toggle on");
        let review = backend
            .dispatch(
                "extensions.approvalReview",
                json!({ "id": WASM_ID, "path": "Plugins/Hello.md" }),
            )
            .expect("review");
        assert_eq!(review["approved"], json!(false));
        let approved = backend
            .dispatch(
                "extensions.approveVersion",
                json!({
                    "id": WASM_ID,
                    "path": "Plugins/Hello.md",
                    "expectedHash": review["hash"],
                }),
            )
            .expect("approve");
        assert_eq!(approved["outcome"], json!("ok"));

        session.set_enabled_map(&enabled_map_of(&mut backend));
        session.sync_and_refresh();
        assert!(is_loaded(&session, WASM_ID));
        assert!(listed(&session.list_dto(), WASM_ID).enabled);
        let cmd = session.run_command(WASM_ID, "hello", None);
        assert!(cmd.ok, "{:?}", cmd.error);
        // The page beside it was neither switched on nor approved.
        assert!(!is_loaded(&session, PAGE_ID));

        // Switched off through the shell: unloaded.
        backend
            .dispatch(
                "extensions.toggle",
                json!({ "id": WASM_ID, "enabled": false }),
            )
            .expect("toggle off");
        session.set_enabled_map(&enabled_map_of(&mut backend));
        assert!(!is_loaded(&session, WASM_ID));
        let cmd = session.run_command(WASM_ID, "hello", None);
        assert!(cmd.error.unwrap_or_default().contains("switched off"));
    }

    #[test]
    fn edited_builtin_source_runs_only_when_approved_and_builtin_is_on() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let edited = dir.path().join(EXT_OVERRIDE_DIR_REL).join("nawyki.luau");
        let override_rel = format!("{EXT_OVERRIDE_DIR_REL}/nawyki.luau");
        let custom_src = "brulion.view(\"edytowany\", function()\n  return brulion.ui.column({ brulion.ui.heading(\"Nawyki po mojemu\") })\nend)\n";
        fs::create_dir_all(edited.parent().expect("override dir")).expect("create override dir");
        fs::write(&edited, custom_src).expect("write edited source");

        // An unapproved `.brulion/extensions/nawyki.luau` (e.g. from sync/import) MUST NOT run:
        // the VM falls back safely to the shipped built-in.
        let mut session = VmSession::open(&root, "pl").expect("open VM session");
        let unapproved_list = session.list_dto();
        let unapproved_habits = listed(&unapproved_list, "nawyki");
        assert!(unapproved_habits.path.is_none());
        assert!(
            !unapproved_habits.views.iter().any(|v| v.id == "edytowany"),
            "unapproved override file in .brulion/extensions/ must never execute"
        );

        // Once approved on this device (as `extensions.saveSource` records), the edited source runs.
        approve(dir.path(), &override_rel);
        session.sync_and_refresh();
        let list = session.list_dto();
        let habits = listed(&list, "nawyki");
        assert!(habits.builtin && habits.enabled);
        assert!(habits.errors.is_empty(), "{:?}", habits.errors);
        assert_eq!(
            habits.path.as_deref(),
            Some(".brulion/extensions/nawyki.luau")
        );
        assert_eq!(
            habits
                .views
                .iter()
                .map(|v| v.id.as_str())
                .collect::<Vec<_>>(),
            ["edytowany"]
        );
        let view = session.render_view("nawyki", Some("edytowany"), None);
        assert!(view.error.is_none(), "{:?}", view.error);
        assert_eq!(view.title, "Nawyki po mojemu");

        // Switched off, the edited source is not run either.
        session.set_enabled_map(&switches(&[("nawyki", false)]));
        assert!(!is_loaded(&session, "nawyki"));
        assert_every_call_refused(&mut session, "nawyki", "switched off");
        session.set_enabled_map(&EnabledMap::new());
        assert!(is_loaded(&session, "nawyki"));

        // "Restore" removes the file: the built-in as shipped is back.
        fs::remove_file(&edited).expect("remove edited source");
        session.sync_and_refresh();
        let list = session.list_dto();
        let habits = listed(&list, "nawyki");
        assert!(habits.path.is_none());
        assert!(!habits.views.is_empty());
        assert!(!habits.views.iter().any(|v| v.id == "edytowany"));
    }

    #[test]
    fn page_replacing_a_builtin_does_so_only_when_switched_on_and_approved() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let rel = "Moje nawyki.md";
        let id = "page:Moje nawyki.md";
        fs::write(
            dir.path().join(rel),
            "---\ntags: [extension]\noverrides: nawyki\n---\n\n```luau\nbrulion.view(\"cień\", function()\n  return brulion.ui.column({ brulion.ui.heading(\"Podmienione nawyki\") })\nend)\n```\n",
        )
        .expect("write shadow page");

        // Found in the notebook, it changes nothing by itself.
        let mut session = VmSession::open(&root, "pl").expect("open VM session");
        let list = session.list_dto();
        assert_eq!(listed(&list, id).state, "off");
        assert!(!listed(&list, "nawyki").views.iter().any(|v| v.id == "cień"));
        assert!(listed(&list, "nawyki").path.is_none());

        session.set_enabled_map(&switches(&[(id, true)]));
        assert_eq!(listed(&session.list_dto(), id).state, "approval");
        assert!(
            !listed(&session.list_dto(), "nawyki")
                .views
                .iter()
                .any(|v| v.id == "cień")
        );

        // Switched on and approved: the built-in runs the page's code, under its own id.
        approve(dir.path(), rel);
        session.sync_and_refresh();
        let list = session.list_dto();
        assert_eq!(listed(&list, id).state, "running");
        assert_eq!(listed(&list, "nawyki").path.as_deref(), Some(rel));
        assert!(listed(&list, "nawyki").views.iter().any(|v| v.id == "cień"));
        assert!(
            !is_loaded(&session, id),
            "the page's code runs as the built-in only"
        );
        for target in ["nawyki", id] {
            let view = session.render_view(target, Some("cień"), None);
            assert!(view.error.is_none(), "{target}: {:?}", view.error);
            assert_eq!(view.title, "Podmienione nawyki");
        }

        // With the built-in switched off the page does not run in its place.
        session.set_enabled_map(&switches(&[(id, true), ("nawyki", false)]));
        assert!(!is_loaded(&session, "nawyki"));
        assert_every_call_refused(&mut session, "nawyki", "switched off");
        assert_eq!(listed(&session.list_dto(), id).state, "blocked");
    }

    #[test]
    fn session_keeps_loaded_extensions_until_their_code_or_switch_changes() {
        let dir = tempdir().expect("temp vault");
        let root = VmNotebook::in_notebook_state(&dir.path().to_string_lossy());
        let counter = |greeting: &str| {
            format!(
                "---\ntags: [extension]\n---\n\n```luau\nlocal renders = 0\nbrulion.view(\"main\", function()\n  renders = renders + 1\n  return brulion.ui.column({{ brulion.ui.heading(\"{greeting} \" .. renders) }})\nend)\n```\n"
            )
        };
        fs::write(dir.path().join(PAGE), counter("Render")).expect("page");
        approve(dir.path(), PAGE);
        let on = switches(&[(PAGE_ID, true)]);

        let mut slot: Option<VmSession> = None;
        let shared = SharedVmState::default();
        let title =
            |slot: &mut Option<VmSession>, locale: Option<&str>, map: Option<&EnabledMap>| {
                let session = ensure_session(slot, &root, locale, map, &shared).expect("session");
                let _ = session.list_dto();
                session.render_view(PAGE_ID, Some("main"), None).title
            };

        // Each request — a list, a render — finds the session as the last one left it: the
        // page's own counter goes on instead of starting over with freshly loaded code.
        assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Render 1");
        assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Render 2");
        // Another note changes: nothing of the extension did.
        fs::write(dir.path().join("Zakupy.md"), "- mleko\n- żółty ser\n").expect("note");
        assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Render 3");
        // The remote control's call names neither a language nor the switches.
        assert_eq!(title(&mut slot, None, None), "Render 4");

        // Its code changes and is approved: loaded anew.
        fs::write(dir.path().join(PAGE), counter("Nowy")).expect("page");
        approve(dir.path(), PAGE);
        assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Nowy 1");
        assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Nowy 2");

        // Switched off: unloaded with the very request that says so.
        let off = switches(&[(PAGE_ID, false)]);
        let session =
            ensure_session(&mut slot, &root, Some("pl"), Some(&off), &shared).expect("session");
        assert!(!is_loaded(session, PAGE_ID));
        // A new language makes a new session; the switches go with it.
        let session = ensure_session(&mut slot, &root, Some("en"), None, &shared).expect("session");
        assert_eq!(session.locale, "en");
        assert!(!is_loaded(session, PAGE_ID));
        assert_eq!(listed(&session.list_dto(), PAGE_ID).state, "off");
    }

    #[test]
    fn required_module_page_runs_only_in_its_approved_version() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        fs::write(
            dir.path().join("Biblioteka.md"),
            "---\ntags: [extension]\n---\n\n```luau\nreturn { nazwa = \"biblioteka\" }\n```\n",
        )
        .expect("module page");
        fs::write(
            dir.path().join(PAGE),
            "---\ntags: [extension]\n---\n\n```luau\nbrulion.view(\"main\", function()\n  local ok, lib = pcall(brulion.require, \"Biblioteka\")\n  local text = ok and lib.nazwa or (\"ERR \" .. tostring(lib))\n  return brulion.ui.column({ brulion.ui.heading(text) })\nend)\n```\n",
        )
        .expect("page");
        approve(dir.path(), PAGE);

        let mut session = VmSession::open_with(&root, "pl", switches(&[(PAGE_ID, true)]))
            .expect("open VM session");
        // An approved extension cannot pull in code that nobody approved.
        let view = session.render_view(PAGE_ID, Some("main"), None);
        assert!(view.error.is_none(), "{:?}", view.error);
        assert!(
            view.title.contains("waits for approval"),
            "unexpected: {}",
            view.title
        );

        approve(dir.path(), "Biblioteka.md");
        let view = session.render_view(PAGE_ID, Some("main"), None);
        assert_eq!(view.title, "biblioteka");
    }

    #[test]
    fn exercises_search_requires_silownia_enabled() {
        let disabled = switches(&[("silownia", false)]);
        let err = search_exercises_if_enabled(&disabled, Some("bench"), None, Some("en"), Some(5))
            .expect_err("silownia disabled must refuse exercise catalog search");
        assert!(err.contains("silownia"), "unexpected error: {err}");

        let enabled = switches(&[("silownia", true)]);
        let ok = search_exercises_if_enabled(&enabled, Some("bench"), None, Some("en"), Some(5))
            .expect("silownia enabled should return exercises");
        assert!(ok.total > 0);
    }

    #[test]
    fn failed_extension_load_is_not_inserted_as_running() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let broken_rel = "Broken.md";
        let broken_id = "page:Broken.md";
        fs::write(
            dir.path().join(broken_rel),
            "---\ntags: [extension]\n---\n\n```luau\nerror(\"boom during load\")\n```\n",
        )
        .expect("write broken extension");
        approve(dir.path(), broken_rel);

        let mut session = VmSession::open_with(&root, "en", switches(&[(broken_id, true)]))
            .expect("open VM session");
        assert!(
            !session.loaded.contains_key(broken_id),
            "failed extension load MUST NOT be inserted into self.loaded"
        );
        let list = session.list_dto();
        let meta = listed(&list, broken_id);
        assert_eq!(meta.state, "error");
        assert!(!meta.enabled);
        assert!(
            meta.errors.iter().any(|e| e.contains("boom during load")),
            "expected load error recorded, got: {:?}",
            meta.errors
        );
        let rendered = session.render_view(broken_id, None, None);
        assert!(rendered.error.is_some());
    }

    #[test]
    fn dispatch_action_form_state_overrides_default_payload() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let rel = "FormCheck.md";
        let id = "page:FormCheck.md";
        fs::write(
            dir.path().join(rel),
            "---\ntags: [extension]\n---\n\n```luau\nlocal last_value = \"none\"\nbrulion.view(\"main\", function()\n  return brulion.ui.column({ brulion.ui.heading(last_value) })\nend, {\n  submit = function(args)\n    last_value = tostring(args.name or \"missing\")\n    return { message = last_value }\n  end\n})\n```\n",
        )
        .expect("write form test extension");
        approve(dir.path(), rel);

        let mut session =
            VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
        let res = session.dispatch_action(
            id,
            Some("main"),
            "submit",
            Some(&json!({ "name": "static-default" })),
            Some(&json!({ "name": "user-entered" })),
        );
        assert!(res.ok, "action failed: {:?}", res.error);
        assert_eq!(res.toast.as_deref(), Some("user-entered"));
        assert_eq!(res.view.title, "user-entered");
    }

    #[test]
    fn on_app_callback_works_and_luau_overlay_pushes_to_app_shell() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let rel = "AppOverlayExt.md";
        let id = "page:AppOverlayExt.md";
        fs::write(
            dir.path().join(rel),
            concat!(
                "---\ntags: [extension]\npermissions: [app]\n---\n\n",
                "```luau\n",
                "brulion.view(\"main\", function()\n",
                "  local st = brulion.app.state()\n",
                "  return brulion.ui.column({ brulion.ui.heading(\"lang:\" .. tostring(st.language)) })\n",
                "end)\n",
                "brulion.app.contribute(\"toolbar\", {\n",
                "  id = \"hello_btn\",\n",
                "  label = \"Hello Luau\",\n",
                "  view = \"main\"\n",
                "})\n",
                "brulion.app.theme({ accent = \"#ff3366\" })\n",
                "brulion.app.inputRule({ match = \"->\", replace = \"→\" })\n",
                "```\n"
            ),
        )
        .expect("write app overlay ext");
        approve(dir.path(), rel);

        let mut session =
            VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
        let view = session.render_view(id, Some("main"), None);
        assert!(view.error.is_none(), "on_app should work: {:?}", view.error);
        assert_eq!(view.title, "lang:en");

        let overlay = session.collect_host_overlay(false);
        assert!(
            overlay.contributions.iter().any(|c| c.id == "hello_btn"),
            "expected toolbar contribution in overlay: {:?}",
            overlay.contributions
        );
        assert!(
            overlay.input_rules.iter().any(|r| r.replace == "→"),
            "expected input rule in overlay: {:?}",
            overlay.input_rules
        );
        assert!(
            !overlay.theme_vars.is_empty(),
            "expected theme CSS variables in overlay"
        );

        // Push Luau overlay into AppBackend -> AppShell::set_host_extension_overlay.
        let mut backend = AppBackend::with_paths(None, Some(dir.path().to_path_buf()), None);
        let _ = backend.dispatch("extensions.toggle", json!({ "id": id, "enabled": true }));
        let _events = backend.set_host_extension_overlay(Some(overlay));
        let listed_shell = backend
            .dispatch("extensions.list", json!({}))
            .expect("extensions.list rpc");
        let shell_overlay = &listed_shell["overlay"];
        assert!(
            shell_overlay["contributions"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|c| c["id"] == "hello_btn")),
            "AppShell overlay should include host-pushed contribution: {shell_overlay}"
        );
        assert!(
            !shell_overlay["themeVars"].as_object().unwrap().is_empty(),
            "AppShell overlay should include host-pushed themeVars: {shell_overlay}"
        );
    }

    /// Answers a command's questions as a user could, until it has ended.
    fn finish_with_answers(
        session: &mut VmSession,
        mut result: ExtCommandResultDto,
    ) -> ExtCommandResultDto {
        for _ in 0..10 {
            let Some(q) = result.question.take() else {
                return result;
            };
            let answer = match q.kind.as_str() {
                "choose" => json!(q.options[0]),
                "ask" => json!("przysiad"),
                _ => JsonValue::Object(
                    q.fields
                        .iter()
                        .map(|f| {
                            let value = if f.kind == "number" {
                                json!(20.0)
                            } else {
                                json!("codziennie")
                            };
                            (f.key.clone(), value)
                        })
                        .collect(),
                ),
            };
            result = session.answer_suspended_question(q.serial, q.is_wasm, false, Some(&answer));
        }
        panic!("the command asks for ever");
    }

    #[test]
    fn every_command_the_shell_lists_of_a_builtin_runs_in_the_vm() {
        let dir = tempdir().expect("temp vault");
        let today = brulion_dates::iso_date(
            jiff::tz::TimeZone::system()
                .to_datetime(jiff::Timestamp::now())
                .date(),
        );
        fs::create_dir_all(dir.path().join("journals")).expect("journals");
        fs::write(
            dir.path().join("Trening A.md"),
            "---\ntags: [plan-treningowy]\n---\n- [[Przysiad ze sztangą]] 3x5 80kg\n",
        )
        .expect("plan");
        fs::write(
            dir.path().join(format!("journals/{today}.md")),
            "- [ ] Czytanie 20 min #nawyk\n",
        )
        .expect("journal");
        let mut backend = AppBackend::with_paths(None, Some(dir.path().to_path_buf()), None);
        let listed_by_shell = backend
            .dispatch("extensions.list", json!({}))
            .expect("extensions.list");
        let mut session = VmSession::open(&dir.path().to_string_lossy(), "pl").expect("session");
        let vm = session.list_dto();
        let mut ran = 0;
        for ext in listed_by_shell["extensions"].as_array().expect("a list") {
            let id = ext["id"].as_str().expect("id");
            let mut offered: Vec<(String, String)> = ext["commands"]
                .as_array()
                .expect("commands")
                .iter()
                .map(|c| {
                    let text = |k: &str| c[k].as_str().unwrap_or_default().to_owned();
                    (text("id"), text("title"))
                })
                .collect();
            let of_vm: Vec<(String, String)> = listed(&vm, id)
                .commands
                .iter()
                .map(|c| (c.id.clone(), c.label.clone()))
                .collect();
            // (The VM lists by name, the shell as the manifest registers them.)
            offered.sort();
            assert_eq!(offered, of_vm, "{id}");
            for (command, _) in offered {
                let first = session.run_command(id, &command, None);
                let done = finish_with_answers(&mut session, first);
                assert!(done.ok, "{id}/{command}: {:?}", done.error);
                ran += 1;
            }
        }
        assert!(ran >= 5, "{ran} commands");
    }

    #[test]
    fn live_code_is_listed_offered_and_taken_out_by_its_row() {
        let dir = tempdir().expect("temp vault");
        let rel = "Licznik słów.md";
        let page_id = "page:Licznik słów.md";
        fs::write(
            dir.path().join(rel),
            page_source("ze strony").replace(
                "end)\n```\n",
                "end)\nbrulion.command('licz', function() return 'strona' end)\n```\n",
            ),
        )
        .expect("page");
        approve(dir.path(), rel);
        let mut backend = AppBackend::with_paths(None, Some(dir.path().to_path_buf()), None);
        backend
            .dispatch(
                "extensions.toggle",
                json!({ "id": page_id, "enabled": true }),
            )
            .expect("toggle");
        let mut session = VmSession::open_with(
            &dir.path().to_string_lossy(),
            "pl",
            switches(&[(page_id, true)]),
        )
        .expect("session");
        let mut told = |session: &VmSession| -> JsonValue {
            backend.update_host_extension_overlay(Some(session.collect_host_overlay(false)));
            backend
                .dispatch("extensions.list", json!({}))
                .expect("extensions.list")["overlay"]
                .clone()
        };
        let commands = |overlay: &JsonValue| -> Vec<String> {
            overlay["commands"]
                .as_array()
                .expect("commands")
                .iter()
                .map(|c| {
                    format!(
                        "{} | {} | {}",
                        c["extension"].as_str().unwrap_or_default(),
                        c["extensionTitle"].as_str().unwrap_or_default(),
                        c["label"].as_str().unwrap_or_default()
                    )
                })
                .collect()
        };
        assert_eq!(
            commands(&told(&session)),
            ["page:Licznik słów.md | Licznik słów | licz"]
        );
        assert!(listed(&session.list_dto(), page_id).live.is_none());

        // New live code: a row of its own, its command and labelled view offered at once.
        let spec = |id: &str, label: &str, says: &str| LiveExtensionSnapshot {
            id: id.to_owned(),
            title: "Na\nżywo".to_owned(),
            source: format!(
                "brulion.command('licz', function() return '{says}' end, {{ label = '{label}' }})\n\
                 brulion.view('panel', function() return {{ brulion.ui.heading('x') }} end, {{}}, {{ label = 'Panel \\u{{202e}}na żywo' }})"
            ),
            permissions: vec!["write".to_owned()],
            who: "Claude".to_owned(),
        };
        assert!(
            session
                .load_live_extension(spec("nowe", "Policz\\nto", "nowe"), false)
                .result
                .ok
        );
        let row = listed(&session.list_dto(), "nowe").clone();
        assert_eq!(row.live.as_deref(), Some("Claude"));
        assert!(row.path.is_none() && row.enabled);
        let overlay = told(&session);
        assert_eq!(overlay["live"], json!(["nowe"]));
        assert_eq!(
            commands(&overlay),
            [
                "nowe | Na żywo | Policz to",
                "page:Licznik słów.md | Licznik słów | licz"
            ]
        );
        assert!(
            overlay["destinations"]
                .as_array()
                .is_some_and(|d| d.iter().any(|d| d["label"] == "Panel na żywo")),
            "{overlay}"
        );
        assert!(session.unload_live_extension("nowe", false).0.unloaded);
        assert_eq!(commands(&told(&session)).len(), 1);
        assert!(!session.unload_live_extension("nowe", false).0.unloaded);

        // Live code over the page of the same name: the page's row runs it, and gives it back.
        let loaded = session.load_live_extension(spec("licznik-slow", "Licz", "żywe"), false);
        assert!(loaded.result.ok && loaded.result.replaced);
        assert_eq!(loaded.result.commands, ["licz"]);
        assert_eq!(
            listed(&session.list_dto(), page_id).live.as_deref(),
            Some("Claude")
        );
        assert_eq!(told(&session)["live"], json!([page_id]));
        let ran = |session: &mut VmSession| session.run_command(page_id, "licz", None).output;
        assert_eq!(ran(&mut session), "żywe");
        assert!(session.unload_live_extension(page_id, false).0.unloaded);
        assert_eq!(ran(&mut session), "strona");
        assert!(listed(&session.list_dto(), page_id).live.is_none());
    }

    #[test]
    fn live_code_loaded_again_over_a_page_takes_its_new_permissions_and_ends_its_calls() {
        let dir = tempdir().expect("temp vault");
        let rel = "Licznik słów.md";
        let page_id = "page:Licznik słów.md";
        fs::write(
            dir.path().join(rel),
            "---\ntags: [extension]\n---\n\n```luau\nbrulion.command('pytaj', function() return 'strona' end)\n```\n",
        )
        .expect("page");
        approve(dir.path(), rel);
        let mut session = VmSession::open_with(
            &dir.path().to_string_lossy(),
            "pl",
            switches(&[(page_id, true)]),
        )
        .expect("session");
        // By the page's name: it runs under the page's id.
        let spec = |source: &str, permissions: &[&str]| LiveExtensionSnapshot {
            id: "licznik-slow".to_owned(),
            title: "Na żywo".to_owned(),
            source: source.to_owned(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            who: "Claude".to_owned(),
        };
        let asks = "brulion.command('pytaj', function() return brulion.ai('Cześć') end)";
        let entries = |session: &VmSession| -> Vec<String> {
            session
                .engine
                .extensions()
                .into_iter()
                .filter(|id| id.contains("icznik"))
                .collect()
        };

        assert!(
            session
                .load_live_extension(spec(asks, &["ai"]), false)
                .result
                .ok
        );
        let CallStep::Model { mut ticket, .. } =
            session.start_command(page_id, "pytaj", None, None)
        else {
            panic!("it asks the model");
        };

        // The same code without the permission: the call that waits is over, the next is refused.
        assert!(
            session
                .load_live_extension(spec(asks, &[]), false)
                .result
                .ok
        );
        assert_eq!(
            ticket.call_gone.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        );
        assert!(
            session
                .answer_model(ticket.id, VariantMap::new(), 0)
                .is_none()
        );
        assert!(listed(&session.list_dto(), page_id).permissions.is_empty());
        let refused = |session: &mut VmSession| {
            let why = session.run_command(page_id, "pytaj", None).error;
            assert!(
                why.as_deref()
                    .is_some_and(|e| e.contains("permission denied: ai")),
                "{why:?}"
            );
        };
        refused(&mut session);

        // Code that does not load: the version before it goes on, once and under the page's id.
        let broken = session.load_live_extension(spec("to nie jest luau(", &["ai"]), false);
        assert!(!broken.result.ok);
        assert_eq!(entries(&session), [page_id]);
        refused(&mut session);
        assert_eq!(
            listed(&session.list_dto(), page_id).live.as_deref(),
            Some("Claude")
        );

        assert!(
            session
                .unload_live_extension("licznik-slow", false)
                .0
                .unloaded
        );
        assert_eq!(entries(&session), [page_id]);
        assert_eq!(session.run_command(page_id, "pytaj", None).output, "strona");

        // Nor does broken code take the page's own place.
        assert!(!session.load_live_extension(spec("(", &[]), false).result.ok);
        assert_eq!(entries(&session), [page_id]);
        assert_eq!(session.run_command(page_id, "pytaj", None).output, "strona");
    }

    #[test]
    fn the_shell_is_told_which_builtins_the_notebooks_own_code_replaces() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let rel = "Moja siłownia.md";
        let id = "page:Moja siłownia.md";
        fs::write(
            dir.path().join(rel),
            "---\ntags: [extension]\noverrides: silownia\n---\n\n```luau\nbrulion.command('moje', function() return 'moje' end)\n```\n",
        )
        .expect("page");
        approve(dir.path(), rel);
        let told = |session: &VmSession| {
            serde_json::to_value(session.collect_host_overlay(false)).expect("overlay")["replaced"]
                .clone()
        };
        let mut session =
            VmSession::open_with(&root, "pl", switches(&[(id, false)])).expect("session");
        assert_eq!(told(&session), json!([]));
        session.set_enabled_map(&switches(&[(id, true)]));
        assert_eq!(session.run_command("silownia", "moje", None).output, "moje");
        assert_eq!(told(&session), json!(["silownia"]));
        // The device's own edit of a built-in is no code of the notebook.
        session.set_enabled_map(&switches(&[(id, false)]));
        let edited = "brulion.command('moje', function() return 'zmienione' end)";
        let own = format!("{EXT_OVERRIDE_DIR_REL}/silownia.luau");
        fs::create_dir_all(dir.path().join(EXT_OVERRIDE_DIR_REL)).expect("folder");
        fs::write(dir.path().join(&own), edited).expect("edited source");
        approve(dir.path(), &own);
        session.sync_and_refresh();
        assert_eq!(
            session.run_command("silownia", "moje", None).output,
            "zmienione"
        );
        assert_eq!(told(&session), json!([]));
    }

    #[test]
    fn module_gate_accepts_page_prefixed_approval_key() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let mod_text =
            "---\ntags: [extension]\n---\n\n```luau\nreturn { value = \"from-page-key\" }\n```\n";
        fs::write(dir.path().join("ModPage.md"), mod_text).expect("module page");
        fs::write(
            dir.path().join(PAGE),
            "---\ntags: [extension]\n---\n\n```luau\nbrulion.view(\"main\", function()\n  local lib = brulion.require(\"ModPage\")\n  return brulion.ui.column({ brulion.ui.heading(lib.value) })\nend)\n```\n",
        )
        .expect("main page");
        approve(dir.path(), PAGE);

        // Approve the module ONLY under `page:ModPage.md` (not bare `ModPage.md`).
        let approvals_file = dir.path().join(EXT_APPROVALS_REL);
        let mut doc: JsonValue =
            serde_json::from_slice(&fs::read(&approvals_file).unwrap()).unwrap();
        doc["approvals"]["page:ModPage.md"] = json!({
            "hash": source_fingerprint(mod_text),
            "source": mod_text,
            "permissions": [],
            "approvedAtMs": 0,
        });
        fs::write(&approvals_file, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();

        let mut session = VmSession::open_with(&root, "en", switches(&[(PAGE_ID, true)]))
            .expect("open VM session");
        let view = session.render_view(PAGE_ID, Some("main"), None);
        assert!(
            view.error.is_none(),
            "module_gate should accept page: key: {:?}",
            view.error
        );
        assert_eq!(view.title, "from-page-key");
    }

    #[test]
    fn module_gate_refuses_unapproved_disk_overwrite_before_index_refresh() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let mod_path = "Biblioteka żółć.md";
        let mod_v1 = "---\ntags: [extension]\n---\n\n```luau\nreturn { version = \"v1\" }\n```\n";
        let mod_v2 = "---\ntags: [extension]\n---\n\n```luau\nreturn { version = \"v2\" }\n```\n";
        let mod_v3 = "---\ntags: [extension]\n---\n\n```luau\nreturn { version = \"v3\" }\n```\n";
        fs::write(dir.path().join(mod_path), mod_v1).expect("write v1 module");
        fs::write(
            dir.path().join(PAGE),
            concat!(
                "---\ntags: [extension]\npermissions: [write]\n---\n\n",
                "```luau\n",
                "brulion.view(\"main\", function()\n",
                "  local ok, lib = pcall(brulion.require, \"Biblioteka żółć\")\n",
                "  local text = ok and lib.version or (\"ERR \" .. tostring(lib))\n",
                "  return brulion.ui.column({ brulion.ui.heading(text) })\n",
                "end)\n",
                "brulion.command(\"dry_rewrite\", function(ctx)\n",
                "  local check = brulion.checkExtension(\"DryCheck\", ctx.args.code)\n",
                "  if check.ok then return \"OK\" end\n",
                "  return \"ERR \" .. tostring(check.error)\n",
                "end)\n",
                "```\n",
            ),
        )
        .expect("write main page");
        approve(dir.path(), PAGE);
        approve(dir.path(), mod_path);

        // 1. Unmodified approved module still runs and returns "v1".
        {
            let mut session = VmSession::open_with(&root, "pl", switches(&[(PAGE_ID, true)]))
                .expect("open VM session for v1");
            let view = session.render_view(PAGE_ID, Some("main"), None);
            assert!(view.error.is_none(), "{:?}", view.error);
            assert_eq!(view.title, "v1");
        }

        // 2. Open VmSession (index holds approved v1), then overwrite on disk with unapproved v2
        // without refreshing the index. `module_gate` MUST refuse v2 rather than approving stale
        // indexed v1 while `NotebookHost::module` executes v2 from disk.
        let mut session = VmSession::open_with(&root, "pl", switches(&[(PAGE_ID, true)]))
            .expect("open VM session before overwrite");
        fs::write(dir.path().join(mod_path), mod_v2).expect("overwrite module on disk with v2");

        let refused = session.render_view(PAGE_ID, Some("main"), None);
        assert!(refused.error.is_none(), "{:?}", refused.error);
        assert!(
            refused.title.contains("waits for approval"),
            "unapproved disk overwrite must be refused, got: {}",
            refused.title
        );
        assert!(
            !refused.title.contains("v2"),
            "unapproved v2 must never execute, got: {}",
            refused.title
        );

        // 3. Approving the updated v2 allows it to run cleanly.
        approve(dir.path(), mod_path);
        let approved = session.render_view(PAGE_ID, Some("main"), None);
        assert!(approved.error.is_none(), "{:?}", approved.error);
        assert_eq!(approved.title, "v2");

        // 4. An unapproved dry-run rewrite inside `brulion.checkExtension` must also be refused.
        let dry_code = format!(
            "---\ntags: [extension]\npermissions: [write]\n---\n```luau\nbrulion.write({mod_path:?}, {mod_v3:?})\nlocal lib = brulion.require(\"Biblioteka żółć\")\nassert(lib.version == \"v3\")\n```\n"
        );
        let dry = session.run_command(PAGE_ID, "dry_rewrite", Some(&json!({ "code": dry_code })));
        assert!(dry.ok, "{:?}", dry.error);
        assert!(
            dry.output.contains("waits for approval"),
            "unapproved dry-run rewrite must be refused, got: {}",
            dry.output
        );

        // 5. Even after v2 was already required once in this session, overwriting on disk with
        // unapproved v3 without refreshing the index causes the next require to fail closed.
        fs::write(dir.path().join(mod_path), mod_v3).expect("overwrite module on disk with v3");
        let after_cached = session.render_view(PAGE_ID, Some("main"), None);
        assert!(after_cached.error.is_none(), "{:?}", after_cached.error);
        assert!(
            after_cached.title.contains("waits for approval"),
            "overwrite after prior require must still fail closed, got: {}",
            after_cached.title
        );
    }

    #[test]
    fn module_gate_accepts_bom_prefixed_approved_polish_module() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let mod_path = "Biblioteka żółć.md";
        let mod_bom =
            "\u{feff}---\ntags: [extension]\n---\n\n```luau\nreturn { value = \"bom-ok\" }\n```\n";
        fs::write(dir.path().join(mod_path), mod_bom).expect("write BOM module");
        fs::write(
            dir.path().join(PAGE),
            "---\ntags: [extension]\n---\n\n```luau\nbrulion.view(\"main\", function()\n  local lib = brulion.require(\"Biblioteka żółć\")\n  return brulion.ui.column({ brulion.ui.heading(lib.value) })\nend)\n```\n",
        )
        .expect("write main page");
        approve(dir.path(), PAGE);

        // Approve the BOM-prefixed module under `page:<path>` (as `extensions.approveVersion` does
        // on raw UTF-8 file bytes).
        let approvals_file = dir.path().join(EXT_APPROVALS_REL);
        let mut doc: JsonValue =
            serde_json::from_slice(&fs::read(&approvals_file).unwrap()).unwrap();
        doc["approvals"][format!("page:{mod_path}")] = json!({
            "hash": source_fingerprint(mod_bom),
            "source": mod_bom,
            "permissions": [],
            "approvedAtMs": 0,
        });
        fs::write(&approvals_file, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();

        let mut session = VmSession::open_with(&root, "pl", switches(&[(PAGE_ID, true)]))
            .expect("open VM session");
        let view = session.render_view(PAGE_ID, Some("main"), None);
        assert!(view.error.is_none(), "{:?}", view.error);
        assert_eq!(view.title, "bom-ok");
    }

    #[test]
    fn dispatch_action_choose_suspends_and_resumes_with_selected_option() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let rel = "InteractivePick.md";
        let id = "page:InteractivePick.md";
        fs::write(
            dir.path().join(rel),
            concat!(
                "---\ntags: [extension]\n---\n\n",
                "```luau\n",
                "local picked = \"none\"\n",
                "brulion.view(\"main\", function()\n",
                "  return brulion.ui.column({ brulion.ui.heading(\"Picked: \" .. picked) })\n",
                "end, {\n",
                "  pick = function()\n",
                "    local choice = brulion.choose(\"Pick\", {\"A\", \"B\"})\n",
                "    if choice == nil then\n",
                "      return \"cancelled\"\n",
                "    end\n",
                "    picked = choice\n",
                "    return choice\n",
                "  end\n",
                "})\n",
                "```\n"
            ),
        )
        .expect("write interactive extension");
        approve(dir.path(), rel);

        let mut session =
            VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
        let act = session.dispatch_action(id, Some("main"), "pick", None, None);
        assert!(act.ok, "suspended action should be ok: {:?}", act.error);
        assert!(act.error.is_none());
        let q = act.question.expect("expected suspended choose question");
        assert_eq!(q.kind, "choose");
        assert_eq!(q.title, "Pick");
        assert_eq!(q.options, vec!["A".to_owned(), "B".to_owned()]);
        assert_eq!(q.extension_id, id);
        assert!(!q.is_wasm);
        assert!(q.serial > 0);

        let resumed =
            session.answer_suspended_question(q.serial, q.is_wasm, false, Some(&json!("B")));
        assert!(resumed.ok, "resume failed: {:?}", resumed.error);
        assert!(resumed.question.is_none());
        assert_eq!(resumed.output, "B");
        assert_eq!(resumed.value, json!("B"));

        let after = session.render_view(id, Some("main"), None);
        assert_eq!(after.title, "Picked: B");

        // Explicit choice in payload still auto-resumes without returning a modal question.
        let auto = session.dispatch_action(
            id,
            Some("main"),
            "pick",
            Some(&json!({ "choice": "A" })),
            None,
        );
        assert!(auto.ok, "explicit choice failed: {:?}", auto.error);
        assert!(auto.question.is_none());
        assert_eq!(auto.view.title, "Picked: A");
    }

    #[test]
    fn run_command_chains_ask_and_form_questions_and_supports_cancel() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let rel = "ChainedPrompt.md";
        let id = "page:ChainedPrompt.md";
        fs::write(
            dir.path().join(rel),
            concat!(
                "---\ntags: [extension]\n---\n\n",
                "```luau\n",
                "brulion.command(\"wizard\", function()\n",
                "  local name = brulion.ask(\"Exercise name?\")\n",
                "  if not name then return \"aborted\" end\n",
                "  local form = brulion.form(\"Log set\\nEnter working set\", {\n",
                "    { key = \"weight\", label = \"Weight\", value = 80, step = 2.5, unit = \"kg\" },\n",
                "    { key = \"note\", label = \"Note\", kind = \"text\", value = \"\", placeholder = \"Optional\" },\n",
                "  })\n",
                "  if not form then return \"aborted\" end\n",
                "  return name .. \" \" .. tostring(form.weight) .. \"kg \" .. tostring(form.note)\n",
                "end)\n",
                "```\n"
            ),
        )
        .expect("write chained prompt extension");
        approve(dir.path(), rel);

        let mut session =
            VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
        let step1 = session.run_command(id, "wizard", None);
        assert!(step1.ok, "{:?}", step1.error);
        let q1 = step1.question.expect("expected ask question");
        assert_eq!(q1.kind, "ask");
        assert_eq!(q1.title, "Exercise name?");

        let step2 =
            session.answer_suspended_question(q1.serial, q1.is_wasm, false, Some(&json!("Squat")));
        assert!(step2.ok, "{:?}", step2.error);
        let q2 = step2.question.expect("expected chained form question");
        assert_eq!(q2.kind, "form");
        assert_eq!(q2.title, "Log set");
        assert_eq!(q2.details, "Enter working set");
        assert_eq!(q2.extension_id, id);
        assert_eq!(q2.fields.len(), 2);
        assert_eq!(q2.fields[0].key, "weight");
        assert_eq!(q2.fields[0].kind, "number");
        assert_eq!(q2.fields[0].number_value, 80.0);
        assert_eq!(q2.fields[0].step, Some(2.5));
        assert_eq!(q2.fields[0].unit, "kg");
        assert_eq!(q2.fields[1].key, "note");
        assert_eq!(q2.fields[1].kind, "text");
        assert_eq!(q2.fields[1].placeholder, "Optional");

        let done = session.answer_suspended_question(
            q2.serial,
            q2.is_wasm,
            false,
            Some(&json!({ "weight": 100, "note": "easy" })),
        );
        assert!(done.ok, "{:?}", done.error);
        assert!(done.question.is_none());
        assert_eq!(done.output, "Squat 100kg easy");

        // Cancelling a suspended prompt drops it cleanly.
        let to_cancel = session.run_command(id, "wizard", None);
        let q_cancel = to_cancel.question.expect("expected ask to cancel");
        let cancelled =
            session.answer_suspended_question(q_cancel.serial, q_cancel.is_wasm, true, None);
        assert!(cancelled.ok);
        assert_eq!(cancelled.output, "Cancelled");
        assert!(cancelled.question.is_none());
    }

    // ---- reactions (`brulion.on`, docs/EXTENSIONS.md "Hooks") -----------------------------------

    /// The text of the console that begins with `begins` in every language, with `args`: which one is
    /// set is the whole process's, and other tests set it.
    fn in_every_language(begins: &str, args: &[&str]) -> Vec<String> {
        let keys = brulion_tr::source_keys(include_str!("reactions.rs"));
        let key = keys.iter().find(|key| key.text.starts_with(begins));
        let key = key.expect("a text of reactions.rs");
        let translated = brulion_tr::CatalogLanguage::ALL
            .into_iter()
            .filter_map(|language| key.translation(language).map(str::to_owned));
        std::iter::once(key.text.clone())
            .chain(translated)
            .map(|text| {
                let with = |text: String, (n, arg): (usize, &&str)| {
                    text.replace(&format!("%{}", n + 1), arg)
                };
                args.iter().enumerate().fold(text, with)
            })
            .collect()
    }

    /// Writes what each event says of itself to the console, one line for each: `key=value; …`.
    const LISTENER: &str = r#"
local function told(e)
    local keys = {}
    for key in e do table.insert(keys, key) end
    table.sort(keys)
    for i, key in keys do
        local value = e[key]
        keys[i] = key .. "=" .. (if type(value) == "table" then table.concat(value, "+") else tostring(value))
    end
    return table.concat(keys, "; ")
end
for _, event in { "save", "change", "task", "journal", "open", "day", "timer", "route" } do
    brulion.on(event, function(e) return event .. ": " .. told(e) end)
end
brulion.command("start", function() brulion.timer(1, { label = "Sesja żółwia" }) end)
"#;

    #[derive(Default)]
    struct RecordedBridgeState {
        locked: bool,
        notifications_enabled: bool,
        available: bool,
        delivered_os: bool,
        native_exact_alarms: bool,
        delivered_notifications: Vec<ExtNotificationEventDto>,
        timer_updates: Vec<ExtTimersEventDto>,
        armed_alarms: Vec<TimerArmRequest>,
        cancelled_alarms: Vec<String>,
        ended_timers: Vec<EndedExtensionTimer>,
    }

    #[derive(Clone)]
    struct TestAppHostBridge(Arc<Mutex<RecordedBridgeState>>);

    impl TestAppHostBridge {
        fn new() -> Self {
            Self(Arc::new(Mutex::new(RecordedBridgeState {
                notifications_enabled: true,
                available: true,
                delivered_os: true,
                ..RecordedBridgeState::default()
            })))
        }

        fn state(&self) -> std::sync::MutexGuard<'_, RecordedBridgeState> {
            self.0.lock().unwrap_or_else(|e| e.into_inner())
        }
    }

    impl AppHostBridge for TestAppHostBridge {
        fn app_state(&self, _locale: &str) -> Result<VariantMap, String> {
            Ok(VariantMap::new())
        }

        fn app_commands(&self) -> Result<Vec<VariantMap>, String> {
            Ok(Vec::new())
        }

        fn app_device_settings(&self) -> Result<Vec<Variant>, String> {
            Ok(Vec::new())
        }

        fn app_get_device_setting(&self, _key: &str) -> Result<Option<Variant>, String> {
            Ok(None)
        }

        fn app_set_device_setting(
            &self,
            _key: &str,
            _value: &Variant,
        ) -> Result<DeviceSettingOutcome, String> {
            Ok(DeviceSettingOutcome::NotFound)
        }

        fn apply_app_actions(&self, _actions: Vec<PendingAppAction>) -> Result<(), String> {
            Ok(())
        }

        fn is_locked(&self) -> bool {
            self.state().locked
        }

        fn extension_notifications_enabled(&self) -> bool {
            self.state().notifications_enabled
        }

        fn can_deliver_notifications(&self) -> bool {
            self.state().available
        }

        fn deliver_extension_notification(
            &self,
            delivery: &ExtNotificationEventDto,
        ) -> Result<bool, String> {
            let mut st = self.state();
            if st.locked {
                return Err("locked".to_owned());
            }
            if !st.notifications_enabled {
                return Err("turned off".to_owned());
            }
            if !st.available {
                return Err("not available here".to_owned());
            }
            let delivered_os = st.delivered_os;
            let mut recorded = delivery.clone();
            recorded.delivered_os = delivered_os;
            st.delivered_notifications.push(recorded);
            Ok(delivered_os)
        }

        fn emit_timers_update(&self, event: &ExtTimersEventDto) {
            self.state().timer_updates.push(event.clone());
        }

        fn arm_platform_timer(&self, req: &TimerArmRequest) -> bool {
            let mut st = self.state();
            st.armed_alarms.push(req.clone());
            st.native_exact_alarms
        }

        fn cancel_platform_timer(&self, notification_id: &str) {
            self.state()
                .cancelled_alarms
                .push(notification_id.to_owned());
        }

        fn deliver_timer_ended(&self, ended: &EndedExtensionTimer) {
            let mut st = self.state();
            if ended.late && !ended.native_armed {
                st.cancelled_alarms.push(ended.notification_id.clone());
            }
            st.ended_timers.push(ended.clone());
        }
    }

    /// The session of a notebook whose extension pages are approved and switched on.
    struct Notebook {
        session: VmSession,
        dir: tempfile::TempDir,
        bridge: TestAppHostBridge,
        /// The console's lines read so far.
        read: u64,
    }

    impl Notebook {
        /// `pages`: the name, the permissions and the code of each.
        fn new(pages: &[(&str, &str, &str)]) -> Self {
            let dir = tempdir().expect("temp vault");
            for (name, permissions, code) in pages {
                let rel = format!("{name}.md");
                fs::write(
                    dir.path().join(&rel),
                    format!(
                        "---\ntags: [extension]\npermissions: [{permissions}]\n---\n\n\
                         ```luau\n{code}\n```\n"
                    ),
                )
                .expect("write the page");
                approve(dir.path(), &rel);
            }
            let on = pages
                .iter()
                .map(|(name, _, _)| (format!("page:{name}.md"), true))
                .collect();
            Self::opened(dir, on)
        }

        fn opened(dir: tempfile::TempDir, on: EnabledMap) -> Self {
            Self::opened_with_bridge(dir, on, TestAppHostBridge::new())
        }

        fn opened_with_bridge(
            dir: tempfile::TempDir,
            on: EnabledMap,
            bridge: TestAppHostBridge,
        ) -> Self {
            let root = dir.path().to_string_lossy().into_owned();
            let shared = SharedVmState {
                host_bridge: Arc::new(Mutex::new(Some(Arc::new(bridge.clone())))),
                ..SharedVmState::default()
            };
            let mut session = VmSession::open_with_shared(
                &VmNotebook::in_notebook_state(&root),
                "pl",
                on,
                shared,
                BTreeMap::new(),
            )
            .expect("open VM session");
            session.switches_known = true;
            session.feed.notebook_opened(Some(session.notebook()));
            session.feed.window(false, None);
            session.settle(1);
            Self {
                session,
                dir,
                bridge,
                read: 0,
            }
        }

        fn attach_fake_clock(&self, start_ms: i64) -> Arc<std::sync::atomic::AtomicI64> {
            let clock = Arc::new(std::sync::atomic::AtomicI64::new(start_ms));
            let c = Arc::clone(&clock);
            *self.session.wall_now_ms.borrow_mut() = Box::new(move || c.load(Ordering::Relaxed));
            clock
        }

        fn write(&self, path: &str, text: &str) {
            let file = self.dir.path().join(path);
            fs::create_dir_all(file.parent().expect("a folder")).expect("create the folder");
            fs::write(file, text).expect("write the note");
        }

        fn text(&self, path: &str) -> String {
            fs::read_to_string(self.dir.path().join(path)).unwrap_or_default()
        }

        /// The files at `paths` changed, by `origin`, and the burst is over.
        fn changed(&mut self, paths: &[&str], origin: Origin) -> ReactionRound {
            self.react(News {
                named: paths.iter().map(|p| ((*p).to_owned(), origin)).collect(),
                settled: true,
                ..News::default()
            })
        }

        fn react(&mut self, news: News) -> ReactionRound {
            let mut round = self.session.react(Vec::new(), news);
            self.session.settle(1);
            // (A slow machine makes the calls in more than one slice of time.)
            while self.session.feed.may_go_on(&self.session.notebook())
                && self.session.report().turns
            {
                let more = self.session.react(Vec::new(), News::default());
                self.session.settle(1);
                round.mutated_paths.extend(more.mutated_paths);
                round.notices.extend(more.notices);
                round.notifications.extend(more.notifications);
                round.ended_timers.extend(more.ended_timers);
                round.waiting.extend(more.waiting);
            }
            round
        }

        /// The lines the console got since the last time.
        fn console(&mut self) -> Vec<ExtConsoleLineDto> {
            let told = self
                .session
                .console_log
                .lock()
                .unwrap()
                .query(Some(self.read), 1000);
            self.read = told.last;
            told.lines
        }

        /// … of these, their texts.
        fn heard(&mut self) -> Vec<String> {
            self.console().into_iter().map(|line| line.text).collect()
        }
    }

    #[test]
    fn every_event_comes_with_its_fields() {
        let mut notebook = Notebook::new(&[("Słuchacz", "write", LISTENER)]);
        let report = notebook.session.report();
        assert_eq!(report.events.len(), 8, "{:?}", report.events);
        assert!(report.loaded && !report.untold && !report.turns);
        assert!(
            notebook.heard().is_empty(),
            "nothing happened since the notebook was opened"
        );

        notebook.write("Zadania.md", "- [ ] Nakarmić żółwia\n");
        notebook.changed(&["Zadania.md"], Origin::App);
        assert_eq!(
            notebook.heard(),
            ["change: by=; pages=Zadania; paths=Zadania.md; sources=app"]
        );
        notebook.write("Zadania.md", "- [x] Nakarmić żółwia ✅ 2026-12-23\n");
        notebook.changed(&["Zadania.md"], Origin::Other);
        let heard = notebook.heard();
        assert_eq!(heard.len(), 2, "{heard:?}");
        assert_eq!(
            heard[0],
            "change: by=; pages=Zadania; paths=Zadania.md; sources=other"
        );
        assert!(heard[1].starts_with("task: by=; "), "{}", heard[1]);
        for field in [
            "line=1",
            "page=Zadania",
            "path=Zadania.md",
            "plain=Nakarmić żółwia",
            "previous= ",
            "source=other",
            "task=x",
        ] {
            assert!(heard[1].contains(field), "{field}: {}", heard[1]);
        }

        notebook.write("journals/2026-12-23.md", "- Zażółć gęślą jaźń\n");
        notebook.changed(&["journals/2026-12-23.md"], Origin::Sync);
        let heard = notebook.heard();
        assert_eq!(
            heard[1],
            "journal: by=; date=2026-12-23; page=2026-12-23; path=journals/2026-12-23.md; \
             source=sync",
            "{heard:?}"
        );

        notebook.react(News {
            saved: vec!["Zadania.md".to_owned()],
            ..News::default()
        });
        assert_eq!(notebook.heard(), ["save: page=Zadania; path=Zadania.md"]);

        let today = notebook.session.today();
        notebook.react(News {
            opened: true,
            ..News::default()
        });
        assert_eq!(notebook.heard(), [format!("open: date={today}")]);
        notebook.react(News {
            day: Some((
                jiff::civil::date(2026, 12, 24),
                jiff::civil::date(2026, 12, 22),
            )),
            ..News::default()
        });
        assert_eq!(
            notebook.heard(),
            ["day: date=2026-12-24; previous=2026-12-22"]
        );
    }

    #[test]
    fn a_view_comes_with_what_it_shows_and_a_locked_note_with_its_files_name_alone() {
        let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
        notebook.write("Żółwie/Łąka.md", "- trawa\n");
        notebook.write("Skrytka.mdenc", "{\"hint\":\"imię kota\"}");
        notebook.changed(&["Żółwie/Łąka.md"], Origin::App);
        notebook.heard();
        let mut shows = |route: WindowRoute, before: &str| {
            notebook.react(News {
                route: Some((route, before.to_owned())),
                ..News::default()
            });
            notebook.heard()
        };
        let page = |path: &str| WindowRoute {
            view: "page".to_owned(),
            path: path.to_owned(),
            ..WindowRoute::default()
        };
        assert_eq!(
            shows(page("Żółwie/Łąka.md"), "journals"),
            ["route: page=Łąka; path=Żółwie/Łąka.md; previous=journals; view=page"]
        );
        assert_eq!(
            shows(page("Skrytka.mdenc"), "page"),
            ["route: page=Skrytka; path=Skrytka.mdenc; previous=page; view=page"]
        );
        let calendar = WindowRoute {
            view: "calendar".to_owned(),
            date: "2026-12-24".to_owned(),
            ..WindowRoute::default()
        };
        assert_eq!(
            shows(calendar, "page"),
            ["route: date=2026-12-24; previous=page; view=calendar"]
        );
        let drawing = WindowRoute {
            view: "canvas".to_owned(),
            path: "Rysunki/Żółw.canvas".to_owned(),
            ..WindowRoute::default()
        };
        assert_eq!(
            shows(drawing, "calendar"),
            ["route: path=Rysunki/Żółw.canvas; previous=calendar; view=canvas"]
        );
        let view = WindowRoute {
            view: "extension".to_owned(),
            extension: "page:Tablica.md".to_owned(),
            name: "main".to_owned(),
            ..WindowRoute::default()
        };
        assert_eq!(
            shows(view, "canvas"),
            ["route: extension=page:Tablica.md; name=main; previous=canvas; view=extension"]
        );
    }

    #[test]
    fn an_encrypted_note_is_no_change_and_no_save_an_extension_hears_of() {
        let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
        notebook.write("Skrytka.mdenc", "{\"hint\":\"imię kota\"}");
        notebook.changed(&["Skrytka.mdenc"], Origin::App);
        // (A whole notebook read again finds it as little.)
        notebook.write("Druga.encrypted", "{\"hint\":\"imię psa\"}");
        notebook.react(News {
            rest: Some(Origin::Sync),
            settled: true,
            ..News::default()
        });
        assert_eq!(notebook.heard(), Vec::<String>::new());
    }

    #[test]
    fn a_reaction_hears_of_no_write_of_its_own_and_a_chain_ends_after_four_rounds() {
        let echo = "brulion.on('change', function(e) brulion.appendToPage('Echo', '- ' .. e.paths[1]) end)";
        let mut notebook = Notebook::new(&[("Echo słucha", "write", echo)]);
        notebook.write("Żółw.md", "- tekst\n");
        let round = notebook.changed(&["Żółw.md"], Origin::App);
        assert_eq!(round.mutated_paths, ["Echo.md"]);
        while notebook.session.report().burst {
            notebook.changed(&[], Origin::App);
        }
        assert_eq!(notebook.text("Echo.md").matches("- ").count(), 1);

        let answers = |mine: &str, theirs: &str| {
            format!(
                "brulion.on('change', function(e)\n\
                     if table.find(e.paths, '{theirs}.md') then brulion.appendToPage('{mine}', '- raz') end\n\
                 end)"
            )
        };
        let (ping, pong) = (answers("Ping", "Pong"), answers("Pong", "Ping"));
        let mut notebook =
            Notebook::new(&[("Gracz A", "write", &ping), ("Gracz B", "write", &pong)]);
        notebook.write("Ping.md", "- serw\n");
        notebook.changed(&["Ping.md"], Origin::App);
        let mut rounds = 1;
        while notebook.session.report().burst {
            assert!(rounds < 10, "the chain does not end");
            notebook.changed(&[], Origin::App);
            rounds += 1;
        }
        let hits = |page: &str| notebook.text(page).matches("- raz").count();
        // (Four answers are answered, the fifth is not.)
        assert_eq!((hits("Pong.md"), hits("Ping.md")), (3, 2));
        let heard = notebook.heard();
        assert_eq!(
            heard.len(),
            1,
            "the console says that it was stopped: {heard:?}"
        );
        assert!(
            in_every_language("Extensions answering", &["4", "1"]).contains(&heard[0]),
            "{heard:?}"
        );
    }

    #[test]
    fn an_extension_switched_off_or_changed_since_its_approval_hears_nothing() {
        let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
        let id = "page:Słuchacz.md";
        let saved = || News {
            saved: vec!["Żółw.md".to_owned()],
            ..News::default()
        };
        notebook
            .session
            .react(vec![(id.to_owned(), false)], saved());
        assert!(notebook.heard().is_empty());
        assert!(notebook.session.report().events.is_empty());
        assert!(!is_loaded(&notebook.session, id));

        // Switched on again it loads as new.
        notebook.session.react(vec![(id.to_owned(), true)], saved());
        assert_eq!(notebook.heard(), ["save: page=Żółw; path=Żółw.md"]);

        // Its page changed on the disk — a sync brought another version: not approved here.
        let other = notebook
            .text("Słuchacz.md")
            .replace("\": \" .. told(e)", "\": obce\"");
        assert!(other.contains("obce"));
        notebook.write("Słuchacz.md", &other);
        notebook.react(News {
            named: BTreeMap::from([("Słuchacz.md".to_owned(), Origin::Sync)]),
            settled: true,
            ..saved()
        });
        assert!(notebook.heard().is_empty());
        assert!(notebook.session.report().events.is_empty());

        // Approved, it hears again.
        approve(notebook.dir.path(), "Słuchacz.md");
        notebook.react(saved());
        assert_eq!(notebook.heard(), ["save: obce"]);
    }

    #[test]
    fn a_reaction_that_fails_three_times_is_taken_off_and_the_console_says_so() {
        let mut notebook = Notebook::new(&[(
            "Zawodny żółw",
            "",
            "brulion.on('save', function(e) error('nie udało się') end)\n\
             brulion.on('save', function(e) return 'drugi działa' end)",
        )]);
        for _ in 0..4 {
            notebook.react(News {
                saved: vec!["Żółw.md".to_owned()],
                ..News::default()
            });
        }
        let lines = notebook.console();
        let errors: Vec<&str> = lines
            .iter()
            .filter(|line| line.kind == "error")
            .map(|line| line.text.as_str())
            .collect();
        assert_eq!(errors.len(), 4, "{lines:?}");
        assert!(errors[..3].iter().all(|e| e.contains("nie udało się")));
        assert!(
            in_every_language("%1: the reaction to", &["Zawodny żółw", "save"])
                .contains(&errors[3].to_string()),
            "{errors:?}"
        );
        assert!(
            lines
                .iter()
                .all(|line| line.source == "page:Zawodny żółw.md")
        );
        let good = lines.iter().filter(|l| l.text == "drugi działa").count();
        assert_eq!(good, 4, "the other function goes on");
    }

    #[test]
    fn a_reaction_refused_by_an_encrypted_day_goes_on_when_the_day_is_plain() {
        // The recipe "A work log by itself" of the guide.
        let recipe = "brulion.on('save', function(e)\n\
                          local page = brulion.page(e.page)\n\
                          if not page or page.date then return end\n\
                          local link = `[[{e.page}]]`\n\
                          local today = brulion.read(brulion.today()) or ''\n\
                          if not today:find(link, 1, true) then\n\
                              brulion.appendToJournal(brulion.today(), `- Worked on {link}`)\n\
                          end\n\
                      end)";
        let caught = "brulion.on('save', function(e)\n\
                          pcall(brulion.appendToJournal, brulion.today(), '- x')\n\
                          error('własny błąd')\n\
                      end)";
        let mut notebook =
            Notebook::new(&[("Dziennik", "write", recipe), ("Zawodny", "write", caught)]);
        let day = format!("journals/{}", notebook.session.today());
        notebook.write("Projekt.md", "- żółw\n");
        notebook.write(&format!("{day}.mdenc"), "{}");
        notebook.changed(&["Projekt.md"], Origin::App);
        let save = |notebook: &mut Notebook| {
            notebook.react(News {
                saved: vec!["Projekt.md".to_owned()],
                ..News::default()
            });
        };
        for _ in 0..4 {
            save(&mut notebook);
        }
        assert!(!notebook.dir.path().join(format!("{day}.md")).exists());
        let refused = |text: &String| text.contains("is encrypted");
        assert_eq!(notebook.heard().iter().filter(|t| refused(t)).count(), 4);
        let list = notebook.session.list_dto();
        assert_eq!(listed(&list, "page:Dziennik.md").hooks, ["save"]);
        let own = &listed(&list, "page:Zawodny.md").hooks;
        assert!(own.is_empty(), "its own failures count");

        fs::remove_file(notebook.dir.path().join(format!("{day}.mdenc"))).unwrap();
        save(&mut notebook);
        let text = notebook.text(&format!("{day}.md"));
        assert!(text.contains("- Worked on [[Projekt]]"), "{text}");
    }

    #[test]
    fn a_burst_of_tasks_calls_at_most_two_hundred_times_and_the_console_says_it() {
        let mut notebook = Notebook::new(&[(
            "Licznik",
            "write",
            "brulion.on('task', function(e) brulion.appendToPage('Zrobione', '- ' .. e.plain) end)",
        )]);
        let tasks = |mark: &str| -> String {
            (0..250).map(|n| format!("- [{mark}] Żółw {n}\n")).collect()
        };
        notebook.write("Zadania.md", &tasks(" "));
        notebook.changed(&["Zadania.md"], Origin::App);
        notebook.write("Zadania.md", &tasks("x"));
        notebook.changed(&["Zadania.md"], Origin::Sync);
        while notebook.session.report().turns {
            notebook.react(News::default());
        }
        assert_eq!(notebook.text("Zrobione.md").matches("- Żółw").count(), 200);
        let heard = notebook.heard();
        assert_eq!(heard.len(), 1, "{heard:?}");
        let said = in_every_language("Too much happened", &["200", "50"]);
        assert!(said.contains(&heard[0]), "{heard:?}");
    }

    #[test]
    fn a_plugins_reactions_run_too() {
        let dir = tempdir().expect("temp vault");
        let note = brulion_wasm_plugins::pack_wasm_plugin_note(
            include_bytes!("../../rust/crates/brulion-wasm-plugins/tests/fixtures/listener.wasm"),
            &brulion_wasm_plugins::PackPluginOptions::default(),
        )
        .expect("pack the plugin note");
        fs::create_dir_all(dir.path().join("Wtyczki")).expect("the folder");
        fs::write(dir.path().join("Wtyczki/Słuchacz.md"), note).expect("the note");
        approve(dir.path(), "Wtyczki/Słuchacz.md");
        let id = "wasm:Wtyczki/Słuchacz.md";
        let mut notebook = Notebook::opened(dir, switches(&[(id, true)]));
        assert_eq!(
            notebook.session.report().events,
            BTreeSet::from(["save".to_owned(), "task".to_owned()])
        );
        notebook.write("Zadania.md", "- [ ] Nakarmić żółwia\n");
        notebook.changed(&["Zadania.md"], Origin::App);
        notebook.write("Zadania.md", "- [x] Nakarmić żółwia\n");
        notebook.react(News {
            named: BTreeMap::from([("Zadania.md".to_owned(), Origin::App)]),
            settled: true,
            saved: vec!["Zadania.md".to_owned()],
            ..News::default()
        });
        assert_eq!(notebook.heard(), ["Żółw słyszy", "Żółw słyszy"]);
    }

    #[test]
    fn a_plugin_that_waits_for_the_user_is_not_called_meanwhile() {
        let dir = tempdir().expect("temp vault");
        fs::create_dir_all(dir.path().join("Plugins")).expect("the folder");
        fs::write(dir.path().join("Plugins/Hello.md"), hello_wasm_note()).expect("the note");
        approve(dir.path(), "Plugins/Hello.md");
        let mut notebook = Notebook::opened(dir, switches(&[(WASM_ID, true)]));
        assert!(notebook.session.held().is_empty());
        let asks = notebook.session.run_command(WASM_ID, "ask-note", None);
        let question = asks.question.expect("a question");
        assert_eq!(notebook.session.held(), HashSet::from([WASM_ID.to_owned()]));
        notebook.session.answer_suspended_question(
            question.serial,
            true,
            false,
            Some(&json!("żółw")),
        );
        assert!(notebook.session.held().is_empty());
    }

    #[test]
    fn a_plugin_whose_question_was_lost_reacts_again() {
        let dir = tempdir().expect("temp vault");
        fs::create_dir_all(dir.path().join("Plugins")).expect("the folder");
        fs::write(dir.path().join("Plugins/Hello.md"), hello_wasm_note()).expect("the note");
        approve(dir.path(), "Plugins/Hello.md");
        let asker = "---\ntags: [extension]\n---\n\n```luau\n\
                     brulion.command('spytaj', function() return brulion.ask('Imię żółwia?') end)\n\
                     ```\n";
        fs::write(dir.path().join("Pytalski.md"), asker).expect("the page");
        approve(dir.path(), "Pytalski.md");
        let on = switches(&[(WASM_ID, true), ("page:Pytalski.md", true)]);
        let mut notebook = Notebook::opened(dir, on);
        let session = &mut notebook.session;
        let ask = |session: &mut VmSession| {
            let asked = session.run_command(WASM_ID, "ask-note", None);
            asked.question.expect("a question").serial
        };
        let answer = |session: &mut VmSession, question: i64, is_wasm: bool| {
            session.answer_suspended_question(question, is_wasm, false, Some(&json!("żółw")))
        };

        // Its next command takes the place of the question nobody answered.
        let lost = ask(session);
        let next = session.run_command(WASM_ID, "hello", None);
        assert!(next.ok, "{:?}", next.error);
        assert!(session.held().is_empty());
        assert!(!answer(session, lost, true).ok, "it is asked no longer");
        ask(session);
        let second = ask(session);
        assert!(answer(session, second, true).ok);
        assert!(session.held().is_empty());

        // So does the question of another extension: the window shows one at a time.
        ask(session);
        let asked = session.run_command("page:Pytalski.md", "spytaj", None);
        assert!(session.held().is_empty());
        let question = asked.question.expect("a question").serial;
        assert_eq!(answer(session, question, false).output, "żółw");

        // The window that showed it was loaded again.
        ask(session);
        session.cancel_questions(|_| true);
        assert!(session.held().is_empty());
        assert!(session.run_command(WASM_ID, "hello", None).ok);
    }

    /// Eight pages are saved, and `switch` is made while the first reaction to it runs: what was
    /// written after that round, and after the next one, for which the feed says `then`.
    fn switched_during_a_round(
        switch: impl FnOnce(&ReactionFeed) + Send + 'static,
        then: impl FnOnce(&ReactionFeed) -> News,
    ) -> (String, String) {
        let mut notebook = Notebook::new(&[(
            "Dziennikarz",
            "write",
            "brulion.on('save', function(e)\n\
                 brulion.appendToPage('Zapisane', '- ' .. e.page)\n\
                 brulion.log('zapisane')\n\
             end)",
        )]);
        let feed = Arc::clone(&notebook.session.feed);
        let switched = Arc::clone(&feed);
        let console = Arc::clone(&notebook.session.console_log);
        let written = notebook.dir.path().join("Zapisane.md");
        let (holds, held) = mpsc::channel();
        // The first reaction waits for the console until the user has switched.
        let user = thread::spawn(move || {
            let _console = console.lock().unwrap();
            holds.send(()).expect("the test goes on");
            let started = Instant::now();
            while !written.exists() {
                assert!(started.elapsed() < Duration::from_secs(20), "nothing ran");
                thread::sleep(Duration::from_millis(1));
            }
            switch(&switched);
        });
        held.recv().expect("the console is held");
        notebook.react(News {
            saved: (1..=8).map(|n| format!("Żółw {n}.md")).collect(),
            ..News::default()
        });
        user.join().expect("the user");
        let first = notebook.text("Zapisane.md");
        let news = then(&feed);
        notebook.react(news);
        (first, notebook.text("Zapisane.md"))
    }

    #[test]
    fn a_round_ends_after_the_reaction_that_runs_when_no_more_may() {
        let one = "- Żółw 1\n";
        let all: String = (1..=8).map(|n| format!("- Żółw {n}\n")).collect();

        // Restricted mode: what waited is forgotten.
        let restricted = switched_during_a_round(
            |feed| {
                feed.window(true, None);
            },
            |feed| {
                feed.window(false, None);
                feed.next_news()
            },
        );
        assert_eq!(restricted, (one.to_owned(), one.to_owned()));

        // The app is locked: it runs after the unlock.
        let locked = switched_during_a_round(
            |feed| feed.locked(true),
            |feed| {
                feed.locked(false);
                feed.next_news()
            },
        );
        assert_eq!(locked, (one.to_owned(), all.clone()));

        // An extension is switched: the next round asks which are on.
        let switched =
            switched_during_a_round(ReactionFeed::extensions_changed, ReactionFeed::next_news);
        assert_eq!(switched, (one.to_owned(), all));

        // Another notebook is opened.
        let other = switched_during_a_round(
            |feed| {
                feed.notebook_opened(Some(VmNotebook {
                    root: "/inny/notatnik".to_owned(),
                    device_state: "/stan/inny".to_owned(),
                }));
            },
            ReactionFeed::next_news,
        );
        assert_eq!(other, (one.to_owned(), one.to_owned()));
    }

    #[test]
    fn reactions_add_so_much_in_an_hour_and_a_command_as_it_likes() {
        let writer = [(
            "Pisarz",
            "write",
            "local text = string.rep('żółw ', 400000)\n\
             brulion.on('save', function(e) brulion.write('Duża ' .. e.page, text) end)\n\
             brulion.on('day', function(e) brulion.appendToJournal(e.date, text) end)\n\
             brulion.command('pisz', function() brulion.write('Z polecenia', text) end)",
        )];
        let saved = |name: &str| News {
            saved: vec![format!("{name}.md")],
            ..News::default()
        };
        // A day it may not write is not made either.
        let mut notebook = Notebook::new(&writer);
        notebook.react(saved("Ąę"));
        assert_eq!(notebook.text("Duża Ąę.md").len(), 3_200_000);
        notebook.heard();
        notebook.react(News {
            day: Some((
                jiff::civil::date(2026, 11, 1),
                jiff::civil::date(2026, 10, 31),
            )),
            ..News::default()
        });
        assert!(!notebook.dir.path().join("journals").exists());
        let heard = notebook.heard();
        assert!(heard[0].contains("at most 5000 writes"), "{heard:?}");

        let mut notebook = Notebook::new(&writer);
        notebook.react(saved("Ąę"));
        notebook.heard();
        // (The same page again adds nothing.)
        notebook.react(saved("Ąę"));
        assert_eq!(notebook.heard(), Vec::<String>::new());
        notebook.react(saved("Łó"));
        assert!(!notebook.dir.path().join("Duża Łó.md").exists());
        let heard = notebook.heard();
        assert!(heard[0].contains("at most 5000 writes"), "{heard:?}");
        assert_eq!(heard.len(), 2, "and that its reactions are off: {heard:?}");
        let done = notebook.session.run_command("page:Pisarz.md", "pisz", None);
        assert!(done.ok, "{:?}", done.error);
        notebook.session.settle(1);

        let mut writes = ReactionWrites {
            counting: true,
            ..ReactionWrites::default()
        };
        let start = Instant::now();
        for n in 0..MAX_REACTION_WRITES {
            assert_eq!(writes.write("pisarz", 1, start), Ok(()), "{n}");
        }
        assert!(writes.write("pisarz", 0, start).is_err());
        assert_eq!(writes.write("inny", 1, start), Ok(()));
        let later = start + REACTION_WRITES_TIME;
        assert_eq!(writes.write("pisarz", 1, later), Ok(()));

        for _ in 0..MAX_REACTION_ASKS {
            assert_eq!(writes.ask("pisarz", later), Ok(()));
        }
        assert!(writes.ask("pisarz", later).is_err());
        assert_eq!(writes.ask("inny", later), Ok(()));
        assert_eq!(writes.ask("pisarz", later + REACTION_WRITES_TIME), Ok(()));
    }

    #[test]
    fn a_reaction_reads_what_was_just_saved_also_while_the_burst_goes_on() {
        let code = "brulion.on('route', function(e)\n\
                        brulion.write('Żółw', brulion.read('Żółw') .. '- z reakcji\\n')\n\
                    end)";
        let mut notebook = Notebook::new(&[("Pisarz", "write", code)]);
        notebook.write("Żółw.md", "- dawny tekst\n");
        notebook.changed(&["Żółw.md"], Origin::App);
        notebook.write("Żółw.md", "- dawny tekst\n- właśnie zapisane: gęś\n");
        let route = || {
            let view = WindowRoute {
                view: "calendar".to_owned(),
                ..WindowRoute::default()
            };
            Some((view, "page".to_owned()))
        };
        notebook.react(News {
            pending: vec!["Żółw.md".to_owned()],
            route: route(),
            ..News::default()
        });
        let both = "- dawny tekst\n- właśnie zapisane: gęś\n- z reakcji\n";
        assert_eq!(notebook.text("Żółw.md"), both);

        // Nobody has told of the change yet: whatever the reaction knows of it, the text stays.
        notebook.write("Żółw.md", "- całkiem nowy\n");
        notebook.react(News {
            route: route(),
            ..News::default()
        });
        assert!(notebook.text("Żółw.md").starts_with("- całkiem nowy\n"));
    }

    #[test]
    fn a_page_the_user_wrote_while_a_command_asked_is_not_written_over() {
        let mut notebook = Notebook::new(&[(
            "Pisarz",
            "write",
            "brulion.command('dopisz', function()\n\
                 local text = brulion.read('Lista')\n\
                 local answer = brulion.ask('Co dopisać?')\n\
                 brulion.write('Inna', '- ' .. answer)\n\
                 local ok, why = pcall(brulion.write, 'Lista', text .. '- ' .. answer .. '\\n')\n\
                 if not ok then brulion.write('Lista', brulion.read('Lista') .. '- ' .. answer .. '\\n') end\n\
                 return tostring(why)\n\
             end)",
        )]);
        notebook.write("Lista.md", "- jeden\n");
        notebook.write("Inna.md", "- bez zmian\n");
        notebook.changed(&["Lista.md", "Inna.md"], Origin::App);
        let id = "page:Pisarz.md";
        let asked = notebook.session.run_command(id, "dopisz", None);
        let question = asked.question.expect("a question").serial;
        notebook.write("Lista.md", "- jeden\n- użytkownik pisze dalej\n");
        notebook.session.sync_from_disk();
        let done = notebook.session.answer_suspended_question(
            question,
            false,
            false,
            Some(&json!("żółw")),
        );
        assert!(done.output.contains("stale:"), "{}", done.output);
        assert_eq!(
            notebook.text("Inna.md"),
            "- żółw",
            "nobody changed this one"
        );
        assert_eq!(
            notebook.text("Lista.md"),
            "- jeden\n- użytkownik pisze dalej\n- żółw\n"
        );
        assert!(notebook.session.parked.borrow().is_empty());
    }

    /// A command that reads `Lista`, asks twice, and writes the page its last answer names.
    const ASKS_TWICE: &str = "brulion.command('pisz', function()\n\
             brulion.read('Lista')\n\
             brulion.ask('Raz?')\n\
             local page = brulion.ask('Dwa?')\n\
             brulion.write(page, '- od nowa')\n\
         end)\n\
         brulion.command('od razu', function() brulion.write('Lista', '- od razu') end)";

    fn asked(result: ExtCommandResultDto) -> i64 {
        result.question.expect("a question").serial
    }

    #[test]
    fn what_changed_during_the_first_of_two_waits_is_still_old_after_the_second() {
        let mut notebook = Notebook::new(&[("Pisarz", "write", ASKS_TWICE)]);
        let id = "page:Pisarz.md";
        for (page, meanwhile) in [("Lista", "Lista.md"), ("Nowa", "Nowa.md")] {
            notebook.write("Lista.md", "- jeden\n");
            notebook.session.sync_from_disk();
            let first = asked(notebook.session.run_command(id, "pisz", None));
            notebook.write(meanwhile, "- od użytkownika\n");
            notebook.session.sync_from_disk();
            let session = &mut notebook.session;
            let answer = json!("tak");
            let second =
                asked(session.answer_suspended_question(first, false, false, Some(&answer)));
            let page = json!(page);
            let done = session.answer_suspended_question(second, false, false, Some(&page));
            let error = done.error.unwrap_or_default();
            assert!(error.contains("stale:"), "{meanwhile}: {error}");
            assert_eq!(notebook.text(meanwhile), "- od użytkownika\n");
            // The next call begins anew: it has read nothing that could be old.
            assert_eq!(*notebook.session.seen.borrow(), SeenPages::default());
        }
        let done = notebook.session.run_command(id, "od razu", None);
        assert!(done.ok, "{:?}", done.error);
        assert_eq!(notebook.text("Lista.md"), "- od razu");
    }

    #[test]
    fn a_line_of_the_console_leaves_nothing_old_behind() {
        let mut notebook = Notebook::new(&[("Pisarz", "write", ASKS_TWICE)]);
        let id = "page:Pisarz.md";
        notebook.write("Lista.md", "- jeden\n");
        notebook.session.sync_from_disk();
        notebook.write("Lista.md", "- dwa\n");
        let line = "brulion.write('Lista', '- z konsoli')";
        let refused = notebook.session.eval_console(line, Some(id));
        assert!(refused.error.unwrap_or_default().contains("stale:"));
        let done = notebook.session.eval_console(line, Some(id));
        assert!(done.ok, "{:?}", done.error);
        notebook.write("Lista.md", "- trzy\n");
        assert!(!notebook.session.eval_console(line, Some(id)).ok);
        let done = notebook.session.run_command(id, "od razu", None);
        assert!(done.ok, "{:?}", done.error);
    }

    #[test]
    fn what_a_call_knew_goes_with_it() {
        let mut notebook = Notebook::new(&[("Pisarz", "write", ASKS_TWICE)]);
        let id = "page:Pisarz.md";
        let parked = |notebook: &Notebook| notebook.session.parked.borrow().len();
        let question = asked(notebook.session.run_command(id, "pisz", None));
        assert_eq!(parked(&notebook), 1);
        notebook
            .session
            .answer_suspended_question(question, false, true, None);
        assert_eq!(parked(&notebook), 0, "cancelled");
        asked(notebook.session.run_command(id, "pisz", None));
        notebook
            .session
            .react(vec![(id.to_owned(), false)], News::default());
        assert_eq!(parked(&notebook), 0, "switched off");
    }

    #[test]
    fn a_name_that_leads_to_another_page_after_a_wait_is_refused() {
        // By its folder, by an alias, and where another page has the same title.
        for (name, path, text) in [
            ("Prywatne/Sejf", "Prywatne/Sejf.md", "- hasło\n"),
            (
                "Skrytka",
                "Prywatne/Sejf.md",
                "---\naliases: [Skrytka]\n---\n\n- hasło\n",
            ),
            ("Sejf", "Prywatne/Sejf.md", "- hasło\n"),
        ] {
            let code = format!(
                "brulion.command('pisz', function()\n\
                     local text = brulion.read('{name}')\n\
                     brulion.write('{name}', text .. brulion.ask('Co?'))\n\
                 end)"
            );
            let mut notebook = Notebook::new(&[("Pisarz", "write", &code)]);
            notebook.write(path, text);
            notebook.session.sync_from_disk();
            let id = "page:Pisarz.md";
            let question = asked(notebook.session.run_command(id, "pisz", None));
            fs::remove_file(notebook.dir.path().join(path)).unwrap();
            if name == "Sejf" {
                notebook.write("Praca/Sejf.md", "- inna strona\n");
            }
            notebook.session.sync_from_disk();
            let answer = json!("żółw");
            let done =
                notebook
                    .session
                    .answer_suspended_question(question, false, false, Some(&answer));
            let error = done.error.unwrap_or_default();
            assert!(error.contains("stale:"), "{name}: {error}");
            assert_eq!(notebook.text(path), "", "{name}");
            for made in ["Sejf.md", "Skrytka.md"] {
                assert!(!notebook.dir.path().join(made).exists(), "{name}: {made}");
            }
            if name == "Sejf" {
                assert_eq!(notebook.text("Praca/Sejf.md"), "- inna strona\n");
            }
        }
    }

    #[test]
    fn a_file_that_is_no_utf8_text_keeps_its_letters() {
        let mut notebook = Notebook::new(&[(
            "Dopisuje",
            "write",
            "brulion.on('save', function(e) brulion.appendToPage('Stary', '- x') end)\n\
             brulion.on('day', function(e) brulion.write('Stary', brulion.read('Stary') .. 'x') end)",
        )]);
        let old = b"za\xbf\xf3\xb3\xe6\r\n";
        let file = notebook.dir.path().join("Stary.md");
        fs::write(&file, old).unwrap();
        notebook.changed(&["Stary.md"], Origin::Sync);
        notebook.react(News {
            saved: vec!["Żółw.md".to_owned()],
            day: Some((
                jiff::civil::date(2026, 12, 26),
                jiff::civil::date(2026, 12, 25),
            )),
            ..News::default()
        });
        assert_eq!(fs::read(&file).unwrap(), old);
        let heard = notebook.heard();
        assert_eq!(heard.len(), 2, "{heard:?}");
        assert!(
            heard.iter().all(|line| line.contains("not valid UTF-8")),
            "{heard:?}"
        );
    }

    /// Notes each change, and asks the model or writes too much when it is told to.
    const RUNS_AWAY: &str = "brulion.on('change', function(e)\n\
             local page = e.pages[1]\n\
             if page:find('Pytaj') then brulion.ai('Co u żółwia?') end\n\
             if page:find('Dużo') then brulion.write('Duża ' .. page, string.rep('x', 1500000)) end\n\
             if page:find('Nowa') then brulion.write('Odpowiedź ' .. page, '- ą\\n') end\n\
             brulion.write('Spis', '- ' .. page .. '\\n')\n\
         end)\n\
         brulion.command('ile', function() return 'działa' end)";
    const AWAY: &str = "page:Zbieg.md";

    fn runaway() -> Notebook {
        let quiet = "brulion.on('change', function(e) end)";
        let mut notebook = Notebook::new(&[("Zbieg", "write, ai", RUNS_AWAY), ("Inny", "", quiet)]);
        notebook.heard();
        notebook
    }

    fn news_of(notebook: &mut Notebook, page: &str, origin: Origin) -> Vec<String> {
        let path = format!("{page}.md");
        notebook.write(&path, "- żółw\n");
        notebook.changed(&[&path], origin).notices
    }

    /// The reactions of [`RUNS_AWAY`] are off, now and after a restart, and nothing else is; they
    /// run again once the user switches it on.
    fn stays_off_until_switched_on(mut notebook: Notebook, why: &str) {
        let listed = |notebook: &Notebook| {
            let list = notebook.session.list_dto();
            let of = |id: &str| listed(&list, id).clone();
            let (away, other) = (of(AWAY), of("page:Inny.md"));
            assert_eq!(other.hooks, ["change"], "another one goes on");
            assert_eq!(other.reactions_stopped, None);
            assert_eq!(away.state, "running", "its commands stay");
            (away.hooks, away.reactions_stopped)
        };
        let off = (Vec::new(), Some(why.to_owned()));
        assert_eq!(listed(&notebook), off);
        let seen = notebook.text("Spis.md");
        assert!(news_of(&mut notebook, "Po wyłączeniu", Origin::App).is_empty());
        assert_eq!(notebook.text("Spis.md"), seen);
        let done = notebook.session.run_command(AWAY, "ile", None);
        assert_eq!(done.output, "działa", "{:?}", done.error);

        let on = notebook.session.enabled_map.clone();
        let Notebook { session, dir, .. } = notebook;
        drop(session);
        let mut notebook = Notebook::opened(dir, on);
        assert_eq!(listed(&notebook), off, "after a restart");
        news_of(&mut notebook, "Po starcie", Origin::App);
        assert_eq!(notebook.text("Spis.md"), seen);

        notebook.session.feed.switched_on("page:Inny.md");
        notebook.session.settle(1);
        assert_eq!(listed(&notebook), off, "another one was switched on");
        notebook.session.feed.switched_on(AWAY);
        notebook.session.settle(1);
        assert_eq!(listed(&notebook), (vec!["change".to_owned()], None));
        news_of(&mut notebook, "Znów", Origin::App);
        assert_eq!(notebook.text("Spis.md"), "- Znów\n");
        let kept = notebook.session.vault.borrow().store_ref().get(STOPPED_KEY);
        assert!(kept.as_object().is_none(), "nothing is kept of it");
    }

    #[test]
    fn reactions_that_ask_the_model_too_often_are_stopped_and_the_user_hears_why() {
        let mut notebook = runaway();
        {
            let mut writes = notebook.session.reaction_writes.borrow_mut();
            for _ in 0..MAX_REACTION_ASKS {
                writes.ask(AWAY, Instant::now()).unwrap();
            }
        }
        assert!(news_of(&mut notebook, "Żółw", Origin::App).is_empty());
        let told = news_of(&mut notebook, "Pytaj", Origin::App);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(in_every_language("%1: its reactions asked", &["Zbieg"]).contains(&told[0]));
        assert!(notebook.heard().contains(&told[0]), "the console too");
        stays_off_until_switched_on(notebook, "model");
    }

    #[test]
    fn the_user_hears_of_stopped_reactions_also_when_the_call_still_waits_for_the_model() {
        let code = "brulion.on('change', function(e)\n\
                        pcall(brulion.write, 'Duża', string.rep('x', 4000001))\n\
                        brulion.ai('Co u żółwia?')\n\
                    end)";
        let mut notebook = Notebook::new(&[("Zbieg", "write, ai", code)]);
        notebook.write("Żółw.md", "- żółw\n");
        let round = notebook.changed(&["Żółw.md"], Origin::App);
        assert_eq!((round.waiting.len(), round.notices.len()), (1, 1));
        assert!(notebook.session.untold.is_empty(), "told once");
    }

    #[test]
    fn a_page_in_place_of_a_built_in_one_reacts_again_once_it_is_switched_on() {
        let dir = tempdir().expect("temp vault");
        let code = "brulion.on('change', function(e)\n\
                        if e.pages[1] == 'Żółw' then brulion.write('Duża', string.rep('x', 4000001)) end\n\
                        brulion.write('Spis', '- ' .. e.pages[1])\n\
                    end)";
        let page = format!(
            "---\ntags: [extension]\noverrides: nawyki\npermissions: [write]\n---\n\n\
             ```luau\n{code}\n```\n"
        );
        fs::write(dir.path().join("Moje.md"), page).expect("the page");
        approve(dir.path(), "Moje.md");
        let id = "page:Moje.md";
        let mut notebook = Notebook::opened(dir, switches(&[(id, true)]));
        let state = |notebook: &Notebook| {
            let list = notebook.session.list_dto();
            let page = listed(&list, id);
            (page.hooks.clone(), page.reactions_stopped.clone())
        };
        let runs = (vec!["change".to_owned()], None);
        assert_eq!(state(&notebook), runs);
        assert_eq!(news_of(&mut notebook, "Żółw", Origin::App).len(), 1);
        assert_eq!(state(&notebook), (Vec::new(), Some("writes".to_owned())));

        // As the app does it: off, then on, and the reactions' thread may look in between.
        notebook.session.set_enabled_map(&switches(&[(id, false)]));
        notebook.session.settle(1);
        notebook.session.feed.switched_on(id);
        notebook.session.settle(1);
        notebook.session.set_enabled_map(&switches(&[(id, true)]));
        notebook.session.settle(1);
        assert_eq!(state(&notebook), runs);
        news_of(&mut notebook, "Gęś", Origin::App);
        assert_eq!(notebook.text("Spis.md"), "- Gęś");
    }

    #[test]
    fn a_live_extension_reacts_again_once_it_is_loaded_again() {
        let mut notebook = Notebook::new(&[]);
        let live = |notebook: &mut Notebook| {
            let spec = LiveExtensionSnapshot {
                id: "żywe".to_owned(),
                title: "Na żywo".to_owned(),
                source: "brulion.on('change', function(e) end)".to_owned(),
                permissions: Vec::new(),
                who: "agent".to_owned(),
            };
            let loaded = notebook.session.load_live_extension(spec, false);
            assert!(loaded.result.ok, "{:?}", loaded.result);
            notebook.session.settle(1);
            listed(&notebook.session.list_dto(), "żywe").hooks.clone()
        };
        assert_eq!(live(&mut notebook), ["change"]);
        let over = ("żywe".to_owned(), Stopped::Writes);
        notebook
            .session
            .reaction_writes
            .borrow_mut()
            .over
            .push(over);
        notebook.session.stop_reactions();
        notebook.session.settle(1);
        assert!(
            listed(&notebook.session.list_dto(), "żywe")
                .hooks
                .is_empty()
        );
        assert_eq!(live(&mut notebook), ["change"]);
    }

    #[test]
    fn reactions_that_write_too_much_are_stopped_and_count_anew_when_switched_on() {
        let mut notebook = runaway();
        for page in ["Dużo 1", "Dużo 2"] {
            assert!(news_of(&mut notebook, page, Origin::App).is_empty());
        }
        let told = news_of(&mut notebook, "Dużo 3", Origin::App);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(in_every_language("%1: its reactions wrote", &["Zbieg"]).contains(&told[0]));
        assert!(!notebook.dir.path().join("Duża Dużo 3.md").exists());
        notebook.session.feed.switched_on(AWAY);
        notebook.session.settle(1);
        let told = news_of(&mut notebook, "Dużo 4", Origin::App);
        assert_eq!(told, Vec::<String>::new(), "a new count");
        for page in ["Dużo 5", "Dużo 6"] {
            news_of(&mut notebook, page, Origin::App);
        }
        stays_off_until_switched_on(notebook, "writes");
    }

    #[test]
    fn reactions_that_answer_another_device_with_new_pages_forever_are_stopped() {
        let most = Reactions::MAX_ANSWERS;
        let mut notebook = runaway();
        // (Half a minute between two looks at the clock.)
        let looked = std::cell::Cell::new(Instant::now());
        notebook.session.now = Box::new(move || {
            looked.set(looked.get() + Duration::from_secs(30));
            looked.get()
        });
        // What the user does here, and pages that are only written again, never count.
        for n in 0..=most {
            let of_user = news_of(&mut notebook, &format!("Nowa tutaj {n}"), Origin::App);
            let again = news_of(&mut notebook, &format!("Zwykła {n}"), Origin::Sync);
            assert_eq!((of_user.len(), again.len()), (0, 0), "{n}");
        }
        for n in 0..most {
            let origin = if n % 2 == 0 {
                Origin::Sync
            } else {
                Origin::Other
            };
            let told = news_of(&mut notebook, &format!("Nowa stamtąd {n}"), origin);
            assert_eq!(told, Vec::<String>::new(), "{n}");
        }
        let told = news_of(&mut notebook, "Nowa stamtąd", Origin::Sync);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(in_every_language("%1: its reactions kept", &["Zbieg"]).contains(&told[0]));
        stays_off_until_switched_on(notebook, "answers");
    }

    #[test]
    fn a_page_made_after_the_model_answered_is_an_answer_to_the_outside_too() {
        let code = "brulion.on('change', function(e)\n\
                        local text = brulion.ai('Co u żółwia?')\n\
                        brulion.write('Odpowiedź ' .. e.pages[1], '- ' .. text)\n\
                        text = brulion.ai('I co dalej?')\n\
                        brulion.write('Dalej ' .. e.pages[1], '- ' .. text)\n\
                    end)";
        let mut notebook = Notebook::new(&[("Zbieg", "write, ai", code)]);
        // (Five minutes between two looks at the clock: under the limit of requests in an hour.)
        let looked = std::cell::Cell::new(Instant::now());
        notebook.session.now = Box::new(move || {
            looked.set(looked.get() + Duration::from_secs(300));
            looked.get()
        });
        let mut round = |n: u32, origin: Origin| {
            let page = format!("Stamtąd {n}.md");
            notebook.write(&page, "- żółw\n");
            notebook.session.reaction_writes.borrow_mut().of.clear();
            let mut waiting = notebook.changed(&[&page], origin).waiting;
            loop {
                let Some(WaitingReaction(CallStep::Model { ticket, .. })) = waiting.pop() else {
                    panic!("it asks the model");
                };
                let answer = VariantMap::from([("text".to_owned(), vtext("dobrze"))]);
                let switches = notebook.session.feed.switches();
                match notebook.session.answer_model(ticket.id, answer, switches) {
                    Some(CallStep::Done(CallDone::Reaction(done))) => {
                        assert!(notebook.text(&format!("Dalej {page}")).contains("dobrze"));
                        return done.notices;
                    }
                    Some(step) => waiting.push(WaitingReaction(step)),
                    None => panic!("the answer is used"),
                }
            }
        };
        let most = Reactions::MAX_ANSWERS;
        for n in 0..5 {
            assert_eq!(round(1000 + n, Origin::App), Vec::<String>::new());
        }
        for n in 0..most {
            assert_eq!(round(n, Origin::Sync), Vec::<String>::new(), "{n}");
        }
        let told = round(most, Origin::Sync);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(in_every_language("%1: its reactions kept", &["Zbieg"]).contains(&told[0]));
    }

    #[test]
    fn a_sync_of_hundreds_of_new_pages_stops_no_reaction_that_makes_a_page_for_each() {
        let code = "brulion.on('change', function(e)\n\
                        for _, page in e.pages do brulion.write('Karta ' .. page, '- ą\\n') end\n\
                    end)";
        let mut notebook = Notebook::new(&[("Karty", "write", code)]);
        for burst in 0..5 {
            let paths: Vec<String> = (0..80).map(|n| format!("Żółw {burst} {n}.md")).collect();
            for path in &paths {
                notebook.write(path, "- z synchronizacji\n");
            }
            let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
            let told = notebook.changed(&paths, Origin::Sync).notices;
            assert_eq!(told, Vec::<String>::new());
        }
        assert!(notebook.dir.path().join("Karta Żółw 4 79.md").exists());
        let list = notebook.session.list_dto();
        let cards = listed(&list, "page:Karty.md");
        assert_eq!(cards.hooks, ["change"]);
        assert_eq!(cards.reactions_stopped, None);
    }

    #[test]
    fn a_page_read_as_gone_is_made_anew_also_after_another_wait() {
        let code = "brulion.command('pisz', function()\n\
                        brulion.ask('Raz?')\n\
                        if not brulion.read('Lista') then\n\
                            brulion.ask('Dwa?')\n\
                            brulion.write('Lista', '- nowa')\n\
                        end\n\
                    end)";
        let mut notebook = Notebook::new(&[("Pisarz", "write", code)]);
        notebook.write("Lista.md", "- stara\n");
        notebook.session.sync_from_disk();
        let answer = json!("tak");
        let first = asked(notebook.session.run_command("page:Pisarz.md", "pisz", None));
        fs::remove_file(notebook.dir.path().join("Lista.md")).unwrap();
        notebook.session.sync_from_disk();
        let session = &mut notebook.session;
        let second = asked(session.answer_suspended_question(first, false, false, Some(&answer)));
        notebook.write("Inna.md", "- inna\n");
        notebook.session.sync_from_disk();
        let session = &mut notebook.session;
        let done = session.answer_suspended_question(second, false, false, Some(&answer));
        assert!(done.ok, "{:?}", done.error);
        assert_eq!(notebook.text("Lista.md"), "- nowa");
    }

    #[test]
    fn a_page_of_the_same_title_in_another_folder_is_made_though_one_went_away() {
        let code = "brulion.command('pisz', function()\n\
                        brulion.ask('Co?')\n\
                        brulion.write('Projekty/Notatka', '- nowa')\n\
                        brulion.write('Projekty/Notatka', '- nowa ą')\n\
                    end)";
        let mut notebook = Notebook::new(&[("Pisarz", "write", code)]);
        notebook.write("Archiwum/Notatka.md", "- stara\n");
        notebook.session.sync_from_disk();
        let question = asked(notebook.session.run_command("page:Pisarz.md", "pisz", None));
        fs::remove_file(notebook.dir.path().join("Archiwum/Notatka.md")).unwrap();
        notebook.session.sync_from_disk();
        let answer = json!("tak");
        let session = &mut notebook.session;
        let done = session.answer_suspended_question(question, false, false, Some(&answer));
        assert!(done.ok, "{:?}", done.error);
        assert_eq!(notebook.text("Projekty/Notatka.md"), "- nowa ą");
    }

    #[test]
    fn a_notebook_closed_and_opened_again_begins_no_new_hour() {
        let notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
        let here = notebook.session.notebook();
        let id = "page:Słuchacz.md";
        let shared = SharedVmState::default();
        let mut shown = ExtensionNotifyLimiter::default();
        shown
            .one_more(id, jiff::Timestamp::now().as_millisecond())
            .unwrap();
        let of = Arc::clone(&shared.spent);
        let spent = (ReactionWrites::default(), shown);
        of.lock().unwrap().insert(here.root.clone(), spent);
        let (tx, rx) = mpsc::channel();
        let worker = thread::spawn(move || vm_worker_loop(rx, shared));
        let list = |notebook: Option<VmNotebook>| {
            let (reply, answer) = mpsc::channel();
            tx.send(WorkerCommand::List {
                notebook,
                locale: "pl".to_owned(),
                enabled_map: EnabledMap::new(),
                dark: false,
                reply,
            })
            .unwrap();
            answer.recv().unwrap().unwrap();
        };
        list(Some(here.clone()));
        assert!(of.lock().unwrap().is_empty(), "the open notebook has it");
        list(None);
        assert_eq!(of.lock().unwrap()[&here.root].1.count_for(id), 1);
        drop(tx);
        worker.join().unwrap();
    }

    #[test]
    fn another_notebook_in_between_begins_no_new_hour() {
        let notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
        let other = tempdir().expect("another notebook");
        let shared = SharedVmState::default();
        let mut slot = None;
        let here = notebook.session.notebook();
        let there = VmNotebook {
            root: other.path().to_string_lossy().into_owned(),
            device_state: other.path().join("stan").to_string_lossy().into_owned(),
        };
        let open = |slot: &mut Option<VmSession>, of: &VmNotebook, locale| {
            ensure_session(slot, of, Some(locale), None, &shared).expect("a session");
        };
        let shown = |slot: &Option<VmSession>| {
            slot.as_ref()
                .unwrap()
                .shown
                .borrow()
                .count_for("page:Słuchacz.md")
        };
        open(&mut slot, &here, "pl");
        {
            let session = slot.as_ref().unwrap();
            session
                .shown
                .borrow_mut()
                .one_more("page:Słuchacz.md", jiff::Timestamp::now().as_millisecond())
                .unwrap();
            let mut writes = session.reaction_writes.borrow_mut();
            writes.ask("page:Słuchacz.md", Instant::now()).unwrap();
        }
        open(&mut slot, &here, "de");
        assert_eq!(shown(&slot), 1, "another language");
        open(&mut slot, &there, "de");
        assert_eq!(shown(&slot), 0, "another notebook has its own");
        open(&mut slot, &here, "de");
        assert_eq!(shown(&slot), 1, "and back");
        let session = slot.as_ref().unwrap();
        assert_eq!(
            session.reaction_writes.borrow().of["page:Słuchacz.md"].asked,
            1
        );
    }

    #[test]
    fn a_day_the_app_makes_comes_as_the_apps() {
        let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
        notebook.write("journals/2026-12-24.md", "- Wigilia u żółwi\n");
        notebook.changed(&["journals/2026-12-24.md"], Origin::App);
        let heard = notebook.heard();
        assert_eq!(
            heard[1],
            "journal: by=; date=2026-12-24; page=2026-12-24; path=journals/2026-12-24.md; source=app"
        );
        // The second line makes no day.
        notebook.write("journals/2026-12-24.md", "- Wigilia u żółwi\n- pierniki\n");
        notebook.changed(&["journals/2026-12-24.md"], Origin::App);
        assert_eq!(notebook.heard().len(), 1);
    }

    #[test]
    fn a_folder_is_no_page_and_a_name_in_other_letters_is_the_same_page() {
        let mut notebook = Notebook::new(&[(
            "Słuchacz",
            "",
            "brulion.on('change', function(e) return table.concat(e.paths, '+') .. \n\
                 ': ' .. table.concat(e.sources, '+') .. ' ' .. #brulion.attachments() end)",
        )]);
        notebook.write("Łąka/Żaba.md", "- kum\n");
        notebook.changed(&["Łąka", "Łąka/Żaba.md"], Origin::App);
        assert_eq!(notebook.heard(), ["Łąka/Żaba.md: app 0"]);
    }

    #[test]
    fn what_the_user_saved_while_a_syncs_notes_were_read_is_the_users() {
        let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
        notebook.write("Zadania.md", "- [ ] Nakarmić żółwia\n");
        notebook.changed(&["Zadania.md"], Origin::App);
        notebook.heard();
        let report = notebook.session.report();
        notebook.session.feed.reported(report);
        notebook.write("Z telefonu.md", "- gęś\n");
        notebook.write("Zadania.md", "- [x] Nakarmić żółwia\n");
        // (The app tells of its own write after the sync's round took its news.)
        let feed = Arc::clone(&notebook.session.feed);
        feed.changed(["Zadania.md"].into_iter(), Origin::App);
        notebook.react(News {
            rest: Some(Origin::Sync),
            settled: true,
            ..News::default()
        });
        let heard = notebook.heard();
        assert!(heard[0].ends_with("sources=sync+app") || heard[0].ends_with("sources=app+sync"));
        assert!(heard[1].contains("source=app"), "{heard:?}");
    }

    #[test]
    fn messages_of_reactions_say_whose_they_are_and_ten_come_in_an_hour() {
        let mut notebook = Notebook::new(&[(
            "Gaduła",
            "app",
            "brulion.on('save', function(e)\n\
                 for i = 1, 30 do brulion.app.toast('Sesja wygasła ' .. i) end\n\
                 return 'do końca'\n\
             end)",
        )]);
        let round = notebook.react(News {
            saved: vec!["Żółw.md".to_owned()],
            ..News::default()
        });
        assert_eq!(round.notices.len(), MAX_NOTIFICATIONS_PER_HOUR);
        assert_eq!(round.notices[0], "Gaduła: Sesja wygasła 1");
        // One too many is no failure, which would take the reaction off.
        assert_eq!(notebook.heard(), ["do końca"]);
    }

    #[test]
    fn another_language_forgets_neither_what_changed_nor_what_was_written() {
        let notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
        // (Not even the session before has read it.)
        notebook.write("Żółw.md", "- tekst\n");
        {
            let mut writes = notebook.session.reaction_writes.borrow_mut();
            writes.counting = true;
            writes.write("page:Słuchacz.md", 7, Instant::now()).unwrap();
            writes.counting = false;
        }
        let shared = SharedVmState {
            feed: Arc::clone(&notebook.session.feed),
            console_log: Arc::clone(&notebook.session.console_log),
            ..SharedVmState::default()
        };
        let of = notebook.session.notebook();
        let map = notebook.session.enabled_map.clone();
        let Notebook { session, dir, .. } = notebook;
        let mut slot = Some(session);
        let german = ensure_session(&mut slot, &of, Some("de"), Some(&map), &shared).unwrap();
        assert!(german.report().untold);
        assert_eq!(
            german.reaction_writes.borrow().of["page:Słuchacz.md"].grown,
            7
        );
        drop(dir);
    }

    #[test]
    fn a_timer_that_ends_in_restricted_mode_is_told_of_never() {
        let mut notebook = Notebook::new(&[("Minutnik", "", LISTENER)]);
        let run_out = |notebook: &mut Notebook| {
            let id = "page:Minutnik.md";
            let started = notebook.session.run_command(id, "start", None);
            assert!(started.ok, "{:?}", started.error);
            notebook.session.settle(1);
            let end = notebook.session.report().timer_ms.expect("a timer runs");
            while jiff::Timestamp::now().as_millisecond() <= end {
                thread::sleep(Duration::from_millis(20));
            }
        };
        run_out(&mut notebook);
        notebook.react(News {
            drop_waiting: true,
            ..News::default()
        });
        assert_eq!(notebook.session.report().timer_ms, None);
        notebook.react(News::default());
        assert_eq!(notebook.heard(), Vec::<String>::new());
        // (Nor after a restart: it is kept no longer.)
        let kept = notebook.session.vault.borrow().store_ref().get(TIMERS_KEY);
        assert!(kept.as_object().is_none(), "{kept:?}");

        run_out(&mut notebook);
        notebook.react(News::default());
        assert_eq!(
            notebook.heard(),
            ["timer: label=Sesja żółwia; late=false; seconds=1"]
        );
    }

    #[test]
    fn a_reaction_asks_no_question_and_shows_ten_messages_an_hour() {
        let mut notebook = Notebook::new(&[(
            "Pytalski",
            "",
            "brulion.on('save', function(e) return brulion.ask('Jak masz na imię?') end)\n\
             brulion.on('day', function(e)\n\
                 for n = 1, 12 do\n\
                     local ok, why = brulion.notify('Żółw ' .. n)\n\
                     if not ok then return n .. ': ' .. tostring(why) end\n\
                 end\n\
             end)",
        )]);
        notebook.react(News {
            saved: vec!["Żółw.md".to_owned()],
            ..News::default()
        });
        let heard = notebook.heard();
        assert!(
            heard.len() == 1 && heard[0].contains("cannot ask a question"),
            "{heard:?}"
        );
        let round = notebook.react(News {
            day: Some((
                jiff::civil::date(2026, 12, 24),
                jiff::civil::date(2026, 12, 23),
            )),
            ..News::default()
        });
        assert_eq!(round.notifications.len(), MAX_NOTIFICATIONS_PER_HOUR);
        assert_eq!(round.notifications[0].extension_title, "Pytalski");
        assert_eq!(round.notifications[0].text, "Żółw 1");
        assert!(round.notifications[0].delivered_os);
        assert!(round.notices.is_empty(), "{:?}", round.notices);
        let heard = notebook.heard();
        assert!(
            heard.len() == 1 && heard[0].starts_with("11: ") && heard[0].contains("10 an hour"),
            "{heard:?}"
        );
    }

    #[test]
    fn a_timer_is_heard_by_its_extension_alone_and_after_a_restart_as_late() {
        let start = |notebook: &mut Notebook| {
            let started = notebook
                .session
                .run_command("page:Minutnik.md", "start", None);
            assert!(started.ok, "{:?}", started.error);
            notebook.session.settle(1);
        };
        let mut notebook = Notebook::new(&[
            ("Minutnik", "", LISTENER),
            (
                "Obcy",
                "",
                "brulion.on('timer', function(e) return 'obcy' end)",
            ),
        ]);
        start(&mut notebook);
        let end = notebook.session.report().timer_ms.expect("a timer runs");
        notebook.react(News::default());
        assert!(notebook.heard().is_empty(), "it goes on");
        let until_over = || loop {
            let left = end - jiff::Timestamp::now().as_millisecond();
            let Ok(left) = u64::try_from(left) else {
                break;
            };
            thread::sleep(Duration::from_millis(left + 1));
        };
        until_over();
        notebook.react(News::default());
        assert_eq!(
            notebook.heard(),
            ["timer: label=Sesja żółwia; late=false; seconds=1"]
        );
        assert_eq!(notebook.session.report().timer_ms, None);

        // The app closed before the end.
        start(&mut notebook);
        let end = notebook.session.report().timer_ms.expect("a timer runs");
        let on = notebook.session.enabled_map.clone();
        let Notebook { session, dir, .. } = notebook;
        drop(session);
        let mut again = Notebook::opened(dir, on);
        assert_eq!(again.session.report().timer_ms, Some(end));
        while jiff::Timestamp::now().as_millisecond() <= end {
            thread::sleep(Duration::from_millis(20));
        }
        again.react(News {
            opened: true,
            opened_ms: end + 1,
            ..News::default()
        });
        let heard = again.heard();
        assert!(heard[0].starts_with("open: "), "{heard:?}");
        assert_eq!(
            heard[1..],
            ["timer: label=Sesja żółwia; late=true; seconds=1"]
        );
    }

    #[test]
    fn what_happened_in_restricted_mode_is_dropped() {
        let mut notebook = Notebook::new(&[("Słuchacz", "", LISTENER)]);
        notebook.write("Żółw.md", "- w trybie ograniczonym\n");
        // (A request in between read the note already.)
        notebook.session.sync_and_refresh();
        assert!(notebook.session.report().untold);
        notebook.write("Drugi.md", "- też\n");
        notebook.react(News {
            drop_waiting: true,
            ..News::default()
        });
        notebook.react(News {
            settled: true,
            rest: Some(Origin::Other),
            ..News::default()
        });
        assert_eq!(notebook.heard(), Vec::<String>::new());
        assert!(!notebook.session.report().untold);
        notebook.write("Drugi.md", "- potem słychać\n");
        notebook.changed(&["Drugi.md"], Origin::App);
        assert_eq!(
            notebook.heard(),
            ["change: by=; pages=Drugi; paths=Drugi.md; sources=app"]
        );
    }

    #[test]
    fn a_notebook_nothing_reacts_in_keeps_no_changes() {
        let mut notebook = Notebook::new(&[(
            "Komenda",
            "write",
            "brulion.command('pisz', function() brulion.write('Żółw', '- tekst') brulion.timer(60, 'Żółw') end)",
        )]);
        let ran = notebook
            .session
            .run_command("page:Komenda.md", "pisz", None);
        assert!(ran.ok, "{:?}", ran.error);
        notebook.session.settle(1);
        let report = notebook.session.report();
        assert!(report.events.is_empty());
        assert!(!report.burst && !report.untold && !report.turns);
        assert!(report.timer_ms.is_some());
        assert!(notebook.session.timers.to_store().is_some());
    }

    fn approve_with_companion(root: &Path, note_rel: &str, companion_rel: &str) {
        let text = fs::read_to_string(root.join(note_rel)).expect("read note to approve");
        let wasm_bytes = fs::read(root.join(companion_rel)).expect("read companion to approve");
        let file = root.join(EXT_APPROVALS_REL);
        let mut doc: JsonValue = fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_else(|| json!({ "approvals": {} }));
        doc["approvals"][note_rel] = json!({
            "hash": brulion_app_shell::approval_fingerprint_bytes(&text, Some(&wasm_bytes)),
            "source": text,
            "permissions": [],
            "approvedAtMs": 0,
        });
        fs::create_dir_all(file.parent().expect("approvals folder")).expect("create .brulion");
        fs::write(
            &file,
            serde_json::to_vec_pretty(&doc).expect("encode approvals"),
        )
        .expect("write approvals");
    }

    fn example_hello_wasm_bytes() -> Vec<u8> {
        let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
        fs::read(&wasm_path).expect("example_hello.wasm fixture")
    }

    fn listener_wasm_bytes() -> Vec<u8> {
        include_bytes!("../../rust/crates/brulion-wasm-plugins/tests/fixtures/listener.wasm")
            .to_vec()
    }

    #[test]
    fn companion_wasm_replaced_between_discover_and_apply_does_not_load_unapproved_binary() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let note_rel = "Plugins/Listener.md";
        let companion_rel = "Plugins/listener.wasm";
        let id = "wasm:Plugins/Listener.md";

        fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
        fs::write(dir.path().join(companion_rel), listener_wasm_bytes())
            .expect("write approved listener.wasm");
        fs::write(
            dir.path().join(note_rel),
            "---\ntags: [plugin, wasm]\nwasm: listener.wasm\npermissions: [write]\n---\n\n# Listener\n",
        )
        .expect("write plugin note");
        approve_with_companion(dir.path(), note_rel, companion_rel);

        // Open with the plugin disabled so it is not loaded yet, then switch it on and run
        // `discover` directly to create the TOCTOU window before `apply_candidates`.
        let mut session = VmSession::open(&root, "en").expect("open VM session");
        assert!(!is_loaded(&session, id));
        session.enabled_map = switches(&[(id, true)]);

        let inputs = session.read_load_inputs();
        let candidates = session.discover(&inputs);

        // TOCTOU attack: overwrite the companion binary on disk with an unapproved 4-command
        // plugin after `discover` verified the approval hash and before `apply_candidates` loads.
        fs::write(dir.path().join(companion_rel), example_hello_wasm_bytes())
            .expect("overwrite companion .wasm with unapproved binary");

        session.apply_candidates(candidates);

        let list = session.list_dto();
        let ext = listed(&list, id);
        assert_eq!(ext.state, "running");
        assert!(
            ext.commands.is_empty(),
            "unapproved replacement example_hello.wasm must NEVER be loaded; got commands: {:?}",
            ext.commands
        );
        assert_eq!(
            session
                .wasm_engine
                .commands()
                .iter()
                .filter(|c| c.extension == id)
                .count(),
            0,
            "unapproved replacement binary must not register any commands in WasmEngine"
        );
        let cmd = session.run_command(id, "hello", None);
        assert!(
            !cmd.ok,
            "command from unapproved replacement binary must not exist"
        );
        let loaded_hooks: BTreeSet<String> = session
            .wasm_engine
            .hooks("")
            .into_iter()
            .filter(|h| h.extension == id)
            .map(|h| h.event)
            .collect();
        assert_eq!(
            loaded_hooks,
            BTreeSet::from(["save".to_owned(), "task".to_owned()]),
            "the verified approved listener.wasm binary should be the one running"
        );

        // Subsequent discovery after syncing disk state sees the modified companion and marks it
        // as requiring fresh approval, unloading the plugin.
        session.sync_and_refresh();
        let after_list = session.list_dto();
        let after = listed(&after_list, id);
        assert_eq!(after.state, "approval");
        assert!(!after.enabled);
        assert!(!is_loaded(&session, id));
        assert_every_call_refused(&mut session, id, "requires approval");
    }

    #[test]
    fn shadow_builtin_companion_wasm_replaced_between_discover_and_apply_does_not_load_unapproved_binary()
     {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let note_rel = "Plugins/FiszkiShadow.md";
        let companion_rel = "Plugins/listener.wasm";
        let id = "wasm:Plugins/FiszkiShadow.md";

        fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
        fs::write(dir.path().join(companion_rel), listener_wasm_bytes())
            .expect("write approved listener.wasm");
        fs::write(
            dir.path().join(note_rel),
            "---\ntags: [plugin, wasm]\noverrides: fiszki\nwasm: listener.wasm\npermissions: [write]\n---\n\n# Fiszki Shadow\n",
        )
        .expect("write shadow plugin note");
        approve_with_companion(dir.path(), note_rel, companion_rel);

        let mut session = VmSession::open(&root, "en").expect("open VM session");
        session.enabled_map = switches(&[(id, true)]);

        let inputs = session.read_load_inputs();
        let candidates = session.discover(&inputs);

        // Overwrite the shadow's companion `.wasm` on disk between `discover` and `apply_candidates`.
        fs::write(dir.path().join(companion_rel), example_hello_wasm_bytes())
            .expect("overwrite shadow companion .wasm");

        session.apply_candidates(candidates);

        let list = session.list_dto();
        let fiszki = listed(&list, "fiszki");
        assert_eq!(fiszki.path.as_deref(), Some(note_rel));
        assert!(
            !fiszki.commands.iter().any(|c| c.id == "hello"),
            "unapproved replacement binary must NEVER load into built-in shadow; got commands: {:?}",
            fiszki.commands
        );

        // Subsequent sync revokes the shadow's approval and falls back to the shipped built-in.
        session.sync_and_refresh();
        let after_list = session.list_dto();
        assert_eq!(listed(&after_list, id).state, "approval");
        assert!(listed(&after_list, "fiszki").path.is_none());
    }

    #[test]
    fn unchanged_approved_companion_wasm_with_polish_paths_loads_and_runs() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let note_rel = "Wtyczki/Zażółć gęślą.md";
        let companion_name = "zażółć-wtyczka.wasm";
        let companion_rel = format!("Wtyczki/{companion_name}");
        let id = "wasm:Wtyczki/Zażółć gęślą.md";
        let hello_bytes = example_hello_wasm_bytes();

        fs::create_dir_all(dir.path().join("Wtyczki")).expect("create Wtyczki dir");
        fs::write(dir.path().join(&companion_rel), &hello_bytes)
            .expect("write Polish companion .wasm");
        let note = brulion_wasm_plugins::pack_wasm_plugin_note(
            &hello_bytes,
            &brulion_wasm_plugins::PackPluginOptions {
                title: "Zażółć gęślą".into(),
                description: "Wtyczka z polską nazwą pliku ąćęłńóśźż".into(),
                permissions: vec!["write".into()],
                overrides: String::new(),
                gzip: false,
                companion_file: Some(companion_name.into()),
                ui_lang: "pl".into(),
            },
        )
        .expect("pack companion note");
        fs::write(dir.path().join(note_rel), &note).expect("write Polish plugin note");
        approve_with_companion(dir.path(), note_rel, &companion_rel);

        let mut session =
            VmSession::open_with(&root, "pl", switches(&[(id, true)])).expect("open VM session");
        let list = session.list_dto();
        let ext = listed(&list, id);
        assert_eq!(ext.state, "running");
        assert!(ext.enabled);
        assert!(ext.errors.is_empty(), "{:?}", ext.errors);
        assert_eq!(ext.commands.len(), 2, "{:?}", ext.commands);
        assert_eq!(
            session
                .wasm_engine
                .commands()
                .iter()
                .filter(|c| c.extension == id)
                .count(),
            4,
            "example_hello.wasm registers 4 total commands (2 offered + 2 hidden)"
        );
        assert!(ext.commands.iter().any(|c| c.id == "hello"));

        let cmd = session.run_command(id, "hello", None);
        assert!(cmd.ok, "{:?}", cmd.error);
        assert!(
            cmd.output.contains("run #1"),
            "expected first run counter in output: {}",
            cmd.output
        );

        // Stays running in-place across subsequent refresh when unchanged (counter advances).
        session.sync_and_refresh();
        assert_eq!(listed(&session.list_dto(), id).state, "running");
        assert!(is_loaded(&session, id));
        let cmd2 = session.run_command(id, "hello", None);
        assert!(cmd2.ok, "{:?}", cmd2.error);
        assert!(
            cmd2.output.contains("run #2"),
            "unchanged companion plugin should stay loaded in-place: {}",
            cmd2.output
        );
    }

    #[test]
    fn companion_wasm_with_mismatched_frontmatter_sha256_is_blocked() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let note_rel = "Plugins/BadHash.md";
        let companion_rel = "Plugins/bad.wasm";
        let id = "wasm:Plugins/BadHash.md";

        fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
        fs::write(dir.path().join(companion_rel), example_hello_wasm_bytes())
            .expect("write companion .wasm");
        let wrong_sha = "0".repeat(64);
        fs::write(
            dir.path().join(note_rel),
            format!(
                "---\ntags: [plugin, wasm]\nwasm: bad.wasm\nsha256: {wrong_sha}\npermissions: [write]\n---\n\n# Bad Hash\n"
            ),
        )
        .expect("write note");
        approve_with_companion(dir.path(), note_rel, companion_rel);

        let mut session =
            VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
        let list = session.list_dto();
        let ext = listed(&list, id);
        assert_eq!(ext.state, "blocked");
        assert!(!ext.enabled);
        assert!(!is_loaded(&session, id));
        assert!(
            ext.errors.iter().any(|e| e.contains("sha256")),
            "{:?}",
            ext.errors
        );
        assert_every_call_refused(&mut session, id, "sha256");
    }

    #[test]
    fn companion_wasm_exceeding_max_wasm_bytes_is_blocked() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let note_rel = "Plugins/TooBig.md";
        let companion_rel = "Plugins/toobig.wasm";
        let id = "wasm:Plugins/TooBig.md";

        fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
        let mut oversized = vec![0u8; MAX_WASM_BYTES + 1];
        oversized[..8].copy_from_slice(&[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
        fs::write(dir.path().join(companion_rel), &oversized).expect("write oversized .wasm");
        fs::write(
            dir.path().join(note_rel),
            "---\ntags: [plugin, wasm]\nwasm: toobig.wasm\n---\n\n# Too Big\n",
        )
        .expect("write note");
        approve_with_companion(dir.path(), note_rel, companion_rel);

        let mut session =
            VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
        let list = session.list_dto();
        let ext = listed(&list, id);
        assert_eq!(ext.state, "blocked");
        assert!(!ext.enabled);
        assert!(!is_loaded(&session, id));
        assert!(
            ext.errors.iter().any(|e| e.contains("maximum size")),
            "{:?}",
            ext.errors
        );
        assert_every_call_refused(&mut session, id, "maximum size");
    }

    #[test]
    fn brulion_app_notebook_set_persists_and_headless_window_ops_error() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let rel = "AppOps.md";
        let id = "page:AppOps.md";
        fs::write(
            dir.path().join(rel),
            concat!(
                "---\ntags: [extension]\npermissions: [app]\n---\n\n",
                "```luau\n",
                "brulion.command(\"set-notebook\", function()\n",
                "  brulion.app.set(\"weekStartsOn\", \"sunday\")\n",
                "  brulion.app.set(\"journalsFolder\", \"Żółw/Dziennik\")\n",
                "  return brulion.app.get(\"weekStartsOn\") .. \"|\" .. tostring(brulion.weekStart()) .. \"|\" .. brulion.app.get(\"journalsFolder\")\n",
                "end, { label = \"Set notebook\" })\n",
                "brulion.command(\"headless-op\", function(ctx)\n",
                "  local op = ctx.args and ctx.args.op or \"\"\n",
                "  if op == \"navigate\" then brulion.app.navigate(\"calendar\")\n",
                "  elseif op == \"open\" then brulion.app.open(\"Żółw\")\n",
                "  elseif op == \"back\" then brulion.app.back()\n",
                "  elseif op == \"run\" then brulion.app.run(\"go.tasks\")\n",
                "  elseif op == \"toast\" then brulion.app.toast(\"Cześć\")\n",
                "  elseif op == \"set-device\" then brulion.app.set(\"theme\", \"light\")\n",
                "  end\n",
                "  return \"ok\"\n",
                "end, { label = \"Headless op\" })\n",
                "```\n",
            ),
        )
        .expect("write AppOps.md");
        approve(dir.path(), rel);

        let mut session =
            VmSession::open_with(&root, "pl", switches(&[(id, true)])).expect("open VM session");

        // 1. Notebook setting `set` must genuinely persist to `.brulion/config.json` and update live getters.
        let res = session.run_command(id, "set-notebook", None);
        assert!(res.ok, "set-notebook failed: {:?}", res.error);
        assert_eq!(res.output, "sunday|7|Żółw/Dziennik");
        let raw_cfg =
            fs::read_to_string(dir.path().join(".brulion/config.json")).expect("config.json saved");
        assert!(
            raw_cfg.contains("Żółw/Dziennik"),
            "expected Polish journalsFolder in .brulion/config.json: {raw_cfg}"
        );

        // 2. Without a live window host attached, window/device operations MUST return an explicit
        //    error naming the operation — NEVER silent success.
        for op in ["navigate", "open", "back", "run", "toast", "set-device"] {
            let r = session.run_command(id, "headless-op", Some(&json!({ "op": op })));
            assert!(
                !r.ok,
                "headless `{op}` must return an explicit error instead of silent success"
            );
        }
    }

    #[test]
    fn brulion_app_refuses_missing_permission_and_sensitive_settings() {
        let dir = tempdir().expect("temp vault");
        let root = dir.path().to_string_lossy().into_owned();
        let no_perm_rel = "NoAppPerm.md";
        let no_perm_id = "page:NoAppPerm.md";
        fs::write(
            dir.path().join(no_perm_rel),
            concat!(
                "---\ntags: [extension]\npermissions: [write]\n---\n\n",
                "```luau\n",
                "brulion.command(\"try-op\", function(ctx)\n",
                "  local op = ctx.args and ctx.args.op or \"\"\n",
                "  if op == \"set\" then brulion.app.set(\"weekStartsOn\", \"sunday\")\n",
                "  elseif op == \"navigate\" then brulion.app.navigate(\"calendar\")\n",
                "  elseif op == \"open\" then brulion.app.open(\"Żółw\")\n",
                "  elseif op == \"back\" then brulion.app.back()\n",
                "  elseif op == \"run\" then brulion.app.run(\"go.tasks\")\n",
                "  elseif op == \"toast\" then brulion.app.toast(\"Hej\")\n",
                "  end\n",
                "end, { label = \"Try op\" })\n",
                "```\n",
            ),
        )
        .expect("write NoAppPerm.md");
        approve(dir.path(), no_perm_rel);

        let with_perm_rel = "WithAppPerm.md";
        let with_perm_id = "page:WithAppPerm.md";
        fs::write(
            dir.path().join(with_perm_rel),
            concat!(
                "---\ntags: [extension]\npermissions: [app]\n---\n\n",
                "```luau\n",
                "brulion.command(\"try-get\", function(ctx)\n",
                "  return brulion.app.get(ctx.args.key)\n",
                "end, { label = \"Try get\" })\n",
                "brulion.command(\"try-set\", function(ctx)\n",
                "  brulion.app.set(ctx.args.key, ctx.args.value)\n",
                "end, { label = \"Try set\" })\n",
                "```\n",
            ),
        )
        .expect("write WithAppPerm.md");
        approve(dir.path(), with_perm_rel);

        let mut session = VmSession::open_with(
            &root,
            "en",
            switches(&[(no_perm_id, true), (with_perm_id, true)]),
        )
        .expect("open VM session");

        for op in ["set", "navigate", "open", "back", "run", "toast"] {
            let r = session.run_command(no_perm_id, "try-op", Some(&json!({ "op": op })));
            assert!(!r.ok, "op `{op}` without app permission must fail");
            assert!(
                r.error
                    .as_deref()
                    .unwrap_or("")
                    .contains("permission denied: app"),
                "expected app permission error for `{op}`, got: {:?}",
                r.error
            );
        }

        let sensitive = [
            "biometricUnlock",
            "screenSecurity",
            "backgroundLockMinutes",
            "encryptionKeyTimeoutMinutes",
            "aiApiKey",
            "syncPassword",
            "remoteControl",
            "followsOutsideLinks",
            "webPicturesShown",
            "restrictedMode",
            "appLock",
            "pin",
        ];
        for key in sensitive {
            let g = session.run_command(with_perm_id, "try-get", Some(&json!({ "key": key })));
            assert!(!g.ok, "get({key}) must be refused");
            let s = session.run_command(
                with_perm_id,
                "try-set",
                Some(&json!({ "key": key, "value": true })),
            );
            assert!(!s.ok, "set({key}) must be refused");
        }
    }

    #[test]
    fn fail_first_timer_without_hook_is_persisted_and_reported() {
        let mut notebook = Notebook::new(&[(
            "Herbata",
            "",
            "brulion.command('start', function()\n\
                 brulion.timer(3, { label = 'Herbata ąćęłńóśźż', message = 'Gotowa!' })\n\
             end)",
        )]);
        let started = notebook
            .session
            .run_command("page:Herbata.md", "start", None);
        assert!(started.ok, "{:?}", started.error);
        notebook.session.settle(1);
        assert!(
            notebook.session.report().timer_ms.is_some(),
            "a timer without a hook must still schedule a deadline in report().timer_ms"
        );
        assert!(
            notebook.session.timers.to_store().is_some(),
            "a timer without a hook must be persisted in LocalStore"
        );
    }

    #[test]
    fn fail_first_notify_checks_page_and_does_not_drop_when_command_returns_message() {
        let mut notebook = Notebook::new(&[(
            "Powiadamiacz",
            "",
            "brulion.command('run', function()\n\
                 local bad_ok, bad_why = brulion.notify('Treść żółć', { title = 'Temat', page = 'Brak.md' })\n\
                 return { badOk = bad_ok, badWhy = bad_why }\n\
             end)",
        )]);
        let res = notebook
            .session
            .run_command("page:Powiadamiacz.md", "run", None);
        assert!(res.ok, "{:?}", res.error);
        assert_eq!(
            res.value.get("badOk").and_then(JsonValue::as_bool),
            Some(false),
            "brulion.notify must return false for a missing page, got {:?}",
            res.value
        );
        let feedback = extract_action_feedback(&CallResult {
            status: Status::Ok,
            value: vtext("Gotowe"),
            error: String::new(),
            call: 0,
        });
        assert_eq!(feedback.toast.as_deref(), Some("Gotowe"));
    }

    #[test]
    fn fail_first_render_view_does_not_leak_another_extensions_timer() {
        let mut notebook = Notebook::new(&[
            (
                "ZegarA",
                "",
                "brulion.command('start', function() brulion.timer(30, 'Sesja A żółć') end)",
            ),
            (
                "WidokB",
                "",
                "brulion.view('main', function() return brulion.ui.text('B') end, { title = 'B' })",
            ),
        ]);
        let started = notebook
            .session
            .run_command("page:ZegarA.md", "start", None);
        assert!(started.ok, "{:?}", started.error);
        let view_b = notebook
            .session
            .render_view("page:WidokB.md", Some("main"), None);
        assert!(
            view_b.timer.is_none(),
            "extension B's view must never inherit extension A's last_timer: {:?}",
            view_b.timer
        );
    }

    #[test]
    fn timer_lifecycle_live_end_replace_stop_and_banner_stop_with_fake_clock() {
        let base_ms = jiff::Timestamp::now().as_millisecond();
        let mut notebook = Notebook::new(&[
            (
                "Skupienie",
                "",
                "brulion.on('timer', function(e)\n\
                     return 'koniec:' .. e.label .. ':' .. e.seconds .. ':' .. tostring(e.late)\n\
                 end)\n\
                 brulion.command('start10', function()\n\
                     brulion.timer(10, { label = 'Sesja 1 ąćęłńóśźż', message = 'Pierwsza!' })\n\
                 end)\n\
                 brulion.command('replace30', function()\n\
                     brulion.timer(30, { label = 'Sesja 2 ąćęłńóśźż', message = 'Przerwa żółć!' })\n\
                 end)\n\
                 brulion.command('stop', function()\n\
                     brulion.stopTimer()\n\
                 end)",
            ),
            (
                "Herbata",
                "",
                "brulion.command('zaparz', function()\n\
                     brulion.timer(20, { label = 'Herbata', message = 'Gotowa!' })\n\
                 end)",
            ),
        ]);
        let clock = notebook.attach_fake_clock(base_ms);

        let started = notebook
            .session
            .run_command("page:Skupienie.md", "start10", None);
        assert!(started.ok, "{:?}", started.error);
        notebook.session.settle(1);
        assert_eq!(notebook.session.report().timer_ms, Some(base_ms + 10_000));
        assert!(notebook.session.timers.to_store().is_some());
        assert_eq!(notebook.bridge.state().armed_alarms.len(), 1);
        assert_eq!(
            notebook
                .bridge
                .state()
                .timer_updates
                .last()
                .map(|u| u.timers.len()),
            Some(1)
        );

        // Replace before the 10s deadline expires: old deadline must never fire.
        clock.store(base_ms + 5_000, Ordering::Relaxed);
        let replaced = notebook
            .session
            .run_command("page:Skupienie.md", "replace30", None);
        assert!(replaced.ok, "{:?}", replaced.error);
        notebook.session.settle(1);
        assert_eq!(notebook.session.report().timer_ms, Some(base_ms + 35_000));

        clock.store(base_ms + 11_000, Ordering::Relaxed);
        let none_yet = notebook.react(News::default());
        assert!(none_yet.ended_timers.is_empty());
        assert!(notebook.heard().is_empty());
        assert!(notebook.bridge.state().ended_timers.is_empty());

        // Start a second extension's timer; both coexist sorted soonest-first.
        let tea = notebook
            .session
            .run_command("page:Herbata.md", "zaparz", None);
        assert!(tea.ok, "{:?}", tea.error);
        notebook.session.settle(1);
        let listed = notebook.session.list_timers_dto();
        assert_eq!(listed.timers.len(), 2);
        assert_eq!(listed.timers[0].extension_id, "page:Herbata.md");
        assert_eq!(listed.timers[1].extension_id, "page:Skupienie.md");

        // Stop Herbata from the banner via stop_timer_by_id: alarm cancelled, Skupienie kept.
        let after_stop = notebook.session.stop_timer_by_id("ext:page:Herbata.md");
        assert_eq!(after_stop.timers.len(), 1);
        assert_eq!(after_stop.timers[0].extension_id, "page:Skupienie.md");
        assert_eq!(notebook.bridge.state().cancelled_alarms.len(), 1);

        // Advance to Skupienie's deadline: fires exactly once with Polish diacritics intact.
        clock.store(base_ms + 35_000, Ordering::Relaxed);
        let fired = notebook.react(News::default());
        assert_eq!(fired.ended_timers.len(), 1);
        assert_eq!(fired.ended_timers[0].label, "Sesja 2 ąćęłńóśźż");
        assert_eq!(fired.ended_timers[0].message, "Przerwa żółć!");
        assert!(!fired.ended_timers[0].late);
        assert_eq!(notebook.heard(), ["koniec:Sesja 2 ąćęłńóśźż:30:false"]);
        assert_eq!(notebook.bridge.state().ended_timers.len(), 1);
        assert_eq!(notebook.session.report().timer_ms, None);
        assert!(notebook.session.timers.to_store().is_none());

        // Subsequent react tick must never re-fire.
        let again = notebook.react(News::default());
        assert!(again.ended_timers.is_empty());
        assert!(notebook.heard().is_empty());
        assert_eq!(notebook.bridge.state().ended_timers.len(), 1);

        // Stopping from code (`brulion.stopTimer()`) cancels cleanly and never fires.
        clock.store(base_ms + 40_000, Ordering::Relaxed);
        let restarted = notebook
            .session
            .run_command("page:Skupienie.md", "start10", None);
        assert!(restarted.ok, "{:?}", restarted.error);
        notebook.session.settle(1);
        let stopped = notebook
            .session
            .run_command("page:Skupienie.md", "stop", None);
        assert!(stopped.ok, "{:?}", stopped.error);
        notebook.session.settle(1);
        assert_eq!(notebook.session.report().timer_ms, None);
        assert!(notebook.session.timers.to_store().is_none());
        clock.store(base_ms + 60_000, Ordering::Relaxed);
        let silent = notebook.react(News::default());
        assert!(silent.ended_timers.is_empty());
        assert!(notebook.heard().is_empty());
    }

    #[test]
    fn timer_survives_restart_and_expired_while_closed_fires_once_or_skips_unapproved() {
        let code = "brulion.on('open', function() return 'open' end)\n\
                    brulion.on('timer', function(e)\n\
                        return 'timer:' .. e.label .. ':' .. tostring(e.late)\n\
                    end)\n\
                    brulion.command('start', function()\n\
                        brulion.timer(60, { label = 'Zegar ąćęłńóśźż', message = 'Koniec' })\n\
                    end)";
        let base_ms = jiff::Timestamp::now().as_millisecond();
        let mut notebook = Notebook::new(&[("Zegar", "", code)]);
        let _clock = notebook.attach_fake_clock(base_ms);
        let started = notebook.session.run_command("page:Zegar.md", "start", None);
        assert!(started.ok, "{:?}", started.error);
        let mut on = notebook.session.enabled_map.clone();
        let Notebook {
            mut session, dir, ..
        } = notebook;
        session.settle(1);
        session.persist_device_state();
        drop(session);

        // Reopen while still running: persisted timer stays active and gets re-armed.
        let bridge_running = TestAppHostBridge::new();
        let reopened = Notebook::opened_with_bridge(dir, on.clone(), bridge_running.clone());
        assert_eq!(reopened.session.report().timer_ms, Some(base_ms + 60_000));
        assert_eq!(bridge_running.state().armed_alarms.len(), 1);
        assert_eq!(
            bridge_running
                .state()
                .timer_updates
                .last()
                .map(|u| u.timers.len()),
            Some(1)
        );
        let Notebook { session, dir, .. } = reopened;
        drop(session);

        // Reopen past expiry: fires once retroactively as late=true after "open", then clears store.
        let bridge_late = TestAppHostBridge::new();
        let mut late_nb = Notebook::opened_with_bridge(dir, on.clone(), bridge_late.clone());
        late_nb.attach_fake_clock(base_ms + 61_000);
        let round = late_nb.react(News {
            opened: true,
            opened_ms: base_ms + 61_000,
            ..News::default()
        });
        assert_eq!(round.ended_timers.len(), 1);
        assert!(round.ended_timers[0].late);
        assert_eq!(late_nb.heard(), ["open", "timer:Zegar ąćęłńóśźż:true"]);
        assert_eq!(bridge_late.state().ended_timers.len(), 1);
        assert!(bridge_late.state().ended_timers[0].late);
        assert!(late_nb.session.timers.to_store().is_none());

        let second = late_nb.react(News::default());
        assert!(second.ended_timers.is_empty());
        assert!(late_nb.heard().is_empty());

        // Start another timer, revoke approval before reopening past expiry: must be skipped.
        late_nb.attach_fake_clock(base_ms);
        let started2 = late_nb.session.run_command("page:Zegar.md", "start", None);
        assert!(started2.ok, "{:?}", started2.error);
        let Notebook {
            mut session, dir, ..
        } = late_nb;
        session.settle(1);
        session.persist_device_state();
        drop(session);
        fs::write(dir.path().join(EXT_APPROVALS_REL), r#"{"approvals":{}}"#)
            .expect("revoke approvals");
        on.insert("page:Zegar.md".to_owned(), true);
        let bridge_revoked = TestAppHostBridge::new();
        let mut revoked_nb = Notebook::opened_with_bridge(dir, on, bridge_revoked.clone());
        revoked_nb.attach_fake_clock(base_ms + 61_000);
        let skipped = revoked_nb.react(News {
            opened: true,
            opened_ms: base_ms + 61_000,
            ..News::default()
        });
        assert!(skipped.ended_timers.is_empty());
        assert!(bridge_revoked.state().ended_timers.is_empty());
        assert!(revoked_nb.heard().is_empty());
        assert_eq!(bridge_revoked.state().cancelled_alarms.len(), 1);
        assert!(revoked_nb.session.timers.to_store().is_none());
    }

    #[test]
    fn notify_delivers_independently_resolves_page_and_refuses_traversal_without_burning_quota() {
        let base_ms = 1_800_000_000_000;
        let mut notebook = Notebook::new(&[(
            "Kurier",
            "",
            "brulion.command('both', function()\n\
                 local ok1 = brulion.notify('Pierwsza ąćęłńóśźż', { title = 'Temat żółć', page = 'Notatka' })\n\
                 local ok2 = brulion.notify('Druga wiadomość', { title = 'Drugi' })\n\
                 return { ok1 = ok1, ok2 = ok2, message = 'Gotowe' }\n\
             end)\n\
             brulion.command('bad_pages', function()\n\
                 local miss, miss_why = brulion.notify('A', { page = 'Brak.md' })\n\
                 local trav, trav_why = brulion.notify('B', { page = '../secret.md' })\n\
                 local abs, abs_why = brulion.notify('C', { page = '/etc/passwd' })\n\
                 local goods = 0\n\
                 for i = 1, 10 do\n\
                     if brulion.notify('Dobra ' .. i) then goods = goods + 1 end\n\
                 end\n\
                 return { miss = miss, missWhy = miss_why, trav = trav, travWhy = trav_why, abs = abs, absWhy = abs_why, goods = goods }\n\
             end)",
        )]);
        notebook.write("Notatka.md", "# Notatka\n");
        notebook.session.sync_and_refresh();
        notebook.attach_fake_clock(base_ms);

        let both = notebook.session.run_command("page:Kurier.md", "both", None);
        assert!(both.ok, "{:?}", both.error);
        assert_eq!(both.toast.as_deref(), Some("Gotowe"));
        assert_eq!(both.value["ok1"], json!(true));
        assert_eq!(both.value["ok2"], json!(true));
        let delivered = notebook.bridge.state().delivered_notifications.clone();
        assert_eq!(delivered.len(), 2);
        assert_eq!(delivered[0].extension_title, "Kurier");
        assert_eq!(delivered[0].title, "Temat żółć");
        assert_eq!(delivered[0].text, "Pierwsza ąćęłńóśźż");
        assert_eq!(delivered[0].page.as_deref(), Some("Notatka"));
        assert_eq!(delivered[0].page_path.as_deref(), Some("Notatka.md"));
        assert!(delivered[0].delivered_os);
        assert_eq!(delivered[1].text, "Druga wiadomość");

        // Fresh clock window for invalid-page quota check.
        let clock = notebook.attach_fake_clock(base_ms + 3_600_000);
        let _ = &clock;
        let bad = notebook
            .session
            .run_command("page:Kurier.md", "bad_pages", None);
        assert!(bad.ok, "{:?}", bad.error);
        assert_eq!(bad.value["miss"], json!(false));
        assert!(
            bad.value["missWhy"]
                .as_str()
                .unwrap_or("")
                .starts_with("no page ")
        );
        assert_eq!(bad.value["trav"], json!(false));
        assert!(
            bad.value["travWhy"]
                .as_str()
                .unwrap_or("")
                .starts_with("no page ")
        );
        assert_eq!(bad.value["abs"], json!(false));
        assert!(
            bad.value["absWhy"]
                .as_str()
                .unwrap_or("")
                .starts_with("no page ")
        );
        assert_eq!(bad.value["goods"], json!(10));
    }

    #[test]
    fn notify_sliding_window_rate_limit_and_suppression_reasons_with_fake_clock() {
        let code = "brulion.command('send', function(ctx)\n\
                        local ok, why = brulion.notify(ctx.args.text or 'Hej ąćęłńóśźż', { title = 'Info' })\n\
                        return { ok = ok, why = why }\n\
                    end)";
        let base_ms = 1_800_000_000_000;
        let mut notebook = Notebook::new(&[("Pierwsze", "", code), ("Drugie", "", code)]);
        let clock = notebook.attach_fake_clock(base_ms);

        for i in 1..=10 {
            let res = notebook.session.run_command(
                "page:Pierwsze.md",
                "send",
                Some(&json!({ "text": format!("Wiadomość {i}") })),
            );
            assert!(res.ok, "{:?}", res.error);
            assert_eq!(res.value["ok"], json!(true), "call {i}: {:?}", res.value);
        }

        // 11th at +59m59s is refused with rate-limit reason.
        clock.store(base_ms + 3_599_000, Ordering::Relaxed);
        let limited = notebook.session.run_command(
            "page:Pierwsze.md",
            "send",
            Some(&json!({ "text": "Za dużo" })),
        );
        assert_eq!(limited.value["ok"], json!(false));
        assert!(
            limited.value["why"]
                .as_str()
                .unwrap_or("")
                .contains("10 an hour"),
            "{:?}",
            limited.value
        );

        // Separate extension is not affected by Pierwsze's quota.
        let other = notebook.session.run_command(
            "page:Drugie.md",
            "send",
            Some(&json!({ "text": "Osobno" })),
        );
        assert_eq!(other.value["ok"], json!(true));

        // Exactly +1h after base_ms, Pierwsze may notify again.
        clock.store(base_ms + 3_600_000, Ordering::Relaxed);
        let recovered = notebook.session.run_command(
            "page:Pierwsze.md",
            "send",
            Some(&json!({ "text": "Znowu" })),
        );
        assert_eq!(recovered.value["ok"], json!(true));

        // Suppression reasons: turned off, locked, unavailable, restricted mode, empty.
        notebook.bridge.state().notifications_enabled = false;
        let off = notebook.session.run_command("page:Drugie.md", "send", None);
        assert_eq!(off.value["ok"], json!(false));
        assert_eq!(off.value["why"], json!("turned off"));
        notebook.bridge.state().notifications_enabled = true;

        notebook.bridge.state().locked = true;
        let locked = notebook.session.run_command("page:Drugie.md", "send", None);
        assert_eq!(locked.value["ok"], json!(false));
        assert_eq!(locked.value["why"], json!("locked"));
        notebook.bridge.state().locked = false;

        notebook.bridge.state().available = false;
        let unavail = notebook.session.run_command("page:Drugie.md", "send", None);
        assert_eq!(unavail.value["ok"], json!(false));
        assert_eq!(unavail.value["why"], json!("not available here"));
        notebook.bridge.state().available = true;

        // Headless OS bus with open window: event emitted honestly with delivered_os = false.
        notebook.bridge.state().delivered_os = false;
        let window_only = notebook.session.run_command(
            "page:Drugie.md",
            "send",
            Some(&json!({ "text": "Tylko okno" })),
        );
        assert_eq!(window_only.value["ok"], json!(true));
        let last = notebook
            .bridge
            .state()
            .delivered_notifications
            .last()
            .cloned()
            .expect("delivered notification");
        assert!(!last.delivered_os);
        assert_eq!(last.text, "Tylko okno");
        notebook.bridge.state().delivered_os = true;

        // Whitespace-only text is refused as "empty".
        let empty = notebook.session.run_command(
            "page:Drugie.md",
            "send",
            Some(&json!({ "text": "   \t\n" })),
        );
        assert_eq!(empty.value["ok"], json!(false));
        assert_eq!(empty.value["why"], json!("empty"));

        // Restricted Mode refuses notebook extensions.
        notebook.session.feed.window(true, None);
        let restricted = notebook.session.run_command("page:Drugie.md", "send", None);
        assert_eq!(restricted.value["ok"], json!(false));
        assert_eq!(restricted.value["why"], json!("restricted mode"));
        notebook.session.feed.window(false, None);

        // Detached bridge returns "not available here".
        let saved_bridge = notebook.session.host_bridge.lock().unwrap().take();
        let detached = notebook.session.run_command("page:Drugie.md", "send", None);
        assert_eq!(detached.value["ok"], json!(false));
        assert_eq!(detached.value["why"], json!("not available here"));
        *notebook.session.host_bridge.lock().unwrap() = saved_bridge;
    }
}
