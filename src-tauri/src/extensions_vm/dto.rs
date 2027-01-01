//! Public IPC DTOs and error-line parsing for the Luau Extensions VM.

use brulion_app_shell::ExtensionAppOverlayDto;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use super::app_bridge::PendingAppAction;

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Runtime metadata for one built-in or vault extension inside the sandboxed WASM VM.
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
    /// True when this plugin is an ephemeral session-only WASM override (clears on restart).
    #[serde(default, skip_serializing_if = "is_false")]
    pub ephemeral: bool,
    /// Active runtime generation counter (`>= 1` once loaded in `WasmEngine`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
    /// Negotiated plugin ABI version (`1` or `2`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abi_version: Option<i32>,
    /// Declared plugin source language (`"rust"` | `"blood"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_lang: Option<String>,
}

/// Result of `ext_vm_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtVmListDto {
    pub available: bool,
    pub vm_version: String,
    pub extensions: Vec<ExtensionRuntimeDto>,
    pub active_vault_path: Option<String>,
    /// Privileged ephemeral WASM plugins staged in memory waiting for explicit UI approval.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_ephemeral: Vec<PendingEphemeralApprovalDto>,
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
    #[serde(rename_all = "camelCase")]
    BuiltinSlot {
        slot: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        fallback: String,
    },
}

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

/// Result of `ext_vm_render_view`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtViewResultDto {
    pub extension_id: String,
    pub view_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub generation: u64,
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
    /// Optional base64-encoded WebAssembly binary payload (`app load --wasm`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm_base64: Option<String>,
}

/// Result of loading a live WASM plugin via `app load` or `pluginApply`.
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abi_version: Option<i32>,
    /// True when privileged permissions were requested and the plugin is staged in memory
    /// waiting for explicit UI approval (`ext_vm_approve_ephemeral`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub pending_approval: bool,
    /// `"running"` | `"pending_approval"` | `"error"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Canonical SHA-256 digest of the staged or loaded WASM binary + permissions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Capabilities declared by the plugin's ABI v2 manifest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declared_caps: Vec<String>,
}

/// Combined outcome of loading a live WASM plugin (result, previous live snapshot for revert,
/// optional staged approval payload to emit to the window, and updated host overlay).
#[derive(Debug, Clone)]
pub struct LiveLoadOutcome {
    pub result: LiveLoadResultDto,
    pub previous: Option<LiveExtensionSnapshot>,
    pub overlay: ExtensionAppOverlayDto,
    pub pending_approval: Option<PendingEphemeralApprovalDto>,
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
// Stage 4: Plugin Tool, Seam, Prompt Sections, and Middleware Worker Outcomes
// ---------------------------------------------------------------------------

/// Result of executing a declared plugin agent tool (`kind: "tool"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginToolCallOutcome {
    pub ok: bool,
    pub plugin_id: String,
    pub toolset_id: String,
    pub tool_name: String,
    pub generation: u64,
    pub output: String,
    pub mutated_paths: Vec<String>,
    pub elapsed_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Result of invoking a declared pure capability seam (`kind: "seam"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSeamCallOutcome {
    pub ok: bool,
    pub plugin_id: String,
    pub seam: String,
    pub key: String,
    pub generation: u64,
    pub value: JsonValue,
    pub elapsed_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Result of collecting and capping `prompt-sections` seam providers across loaded plugins.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSectionsCollectOutcome {
    pub sections: Vec<brulion_wasm_plugins::PromptSectionOutput>,
    pub warnings: Vec<String>,
    pub events: Vec<brulion_wasm_plugins::MiddlewareAuditEvent>,
}

/// Typed waterfall middleware invocation request routed to the Extensions VM worker.
#[derive(Debug, Clone)]
pub enum MiddlewareRunRequest {
    AgentPreStep(brulion_wasm_plugins::AgentPreStepInput),
    ToolsPreExecute(brulion_wasm_plugins::ToolsPreExecuteInput),
    ToolsPostExecute(brulion_wasm_plugins::ToolsPostExecuteInput),
    AgentTurnStopping(brulion_wasm_plugins::AgentTurnStoppingInput),
}

/// Typed waterfall middleware outcome returned from the Extensions VM worker.
#[derive(Debug, Clone)]
pub enum MiddlewareRunOutcome {
    AgentPreStep(brulion_wasm_plugins::AgentPreStepResult),
    ToolsPreExecute(brulion_wasm_plugins::ToolsPreExecuteResult),
    ToolsPostExecute(brulion_wasm_plugins::ToolsPostExecuteResult),
    AgentTurnStopping(brulion_wasm_plugins::AgentTurnStoppingResult),
}

// ---------------------------------------------------------------------------
// Stage 5: Ephemeral Approval, Export, and Blood Scratch / REPL DTOs
// ---------------------------------------------------------------------------

/// Payload emitted via `brulion://ephemeral-plugin-approval` and listed in
/// `ExtVmListDto::pending_ephemeral` for privileged ephemeral WASM plugins waiting
/// for explicit user UI approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingEphemeralApprovalDto {
    pub id: String,
    pub title: String,
    pub who: String,
    pub sha256: String,
    pub byte_len: usize,
    pub source_lang: String,
    pub abi_version: i32,
    pub permissions: Vec<String>,
    pub declared_caps: Vec<String>,
    pub commands: Vec<ExtensionCommandRefDto>,
    pub views: Vec<ExtensionViewRefDto>,
    pub contributions: Vec<String>,
    pub decorators: Vec<String>,
    pub toolset_ids: Vec<String>,
    pub seam_keys: Vec<String>,
    pub middleware: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

/// Result of `ext_vm_approve_ephemeral` (Tauri WebView command only — never on IPC).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EphemeralApproveResultDto {
    pub ok: bool,
    /// `"ok" | "changed" | "not_found" | "error"`
    pub outcome: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Worker outcome of `ext_vm_approve_ephemeral` carrying revert/overlay metadata for `commands.rs`.
#[derive(Debug, Clone)]
pub(crate) struct EphemeralApproveOutcome {
    pub result: EphemeralApproveResultDto,
    pub previous: Option<LiveExtensionSnapshot>,
    pub title: String,
    pub permissions: Vec<String>,
    pub who: String,
    pub overlay: Option<ExtensionAppOverlayDto>,
}

/// Result of `ext_vm_export_ephemeral` and IPC `pluginExport`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EphemeralExportResultDto {
    pub ok: bool,
    pub path: String,
    pub sha256: String,
    pub requires_approval: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Result of `ext_vm_blood_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BloodToolchainStatusDto {
    pub available: bool,
    pub platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blood_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blood_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm_ld_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
