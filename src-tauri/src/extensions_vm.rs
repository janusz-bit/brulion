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

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Instant;

use brulion_app_shell::{ShellEvent, VaultChangeReason};
use brulion_extensions::builtin::{builtin_extension, builtin_extensions, builtin_for};
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::pageextension::{
    extension_code, extension_id, is_extension_page, read_page_extension,
};
use brulion_extensions::viewtree::{
    self, CardPart, ChartKind, CheckState, Control, Line, LineContent, MenuItem, Target, TextSize,
    check_state_name, day_state_name, parse_view, tone_name,
};
use brulion_extensions::{
    CallResult, DataValue, Engine, Extension, Host, Limits, Status, Variant, VariantExt,
    VariantMap, ViewInfo, vtext,
};
use brulion_index::{Links, VaultIndex, reads_text};
use brulion_notebook::dialect_config;
use brulion_text::fold_key;
use brulion_util::paths as vault_paths;
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};
use brulion_wasm_plugins::{
    WasmEngine, WasmLimits, WasmPayloadSource, WasmPlugin, builtin_wasm_plugin,
    is_wasm_plugin_page, read_wasm_plugin_page,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::AppBackend;
use crate::paths::{normalize_root_str, validate_root};
use crate::rpc::SHELL_EVENT;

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

/// Maximum formatted output bytes returned from console or command execution.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;

/// Default and hard maximum result limits for exercise catalog search.
const DEFAULT_EXERCISES_LIMIT: usize = 40;
const MAX_EXERCISES_LIMIT: usize = 200;

type EnabledMap = HashMap<String, bool>;
type ExerciseInstructionsMap = HashMap<String, Vec<String>>;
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
    pub enabled: bool,
    pub permissions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub commands: Vec<ExtensionCommandRefDto>,
    pub views: Vec<ExtensionViewRefDto>,
    pub errors: Vec<String>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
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
    pub mutated_paths: Vec<String>,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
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

/// Localized muscle group option for exercise catalog filtering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExerciseMuscleGroupDto {
    pub id: String,
    pub label: String,
    pub count: usize,
}

/// One exercise returned by `ext_vm_exercises_search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExerciseItemDto {
    pub id: String,
    pub name: String,
    pub name_pl: String,
    pub name_en: String,
    pub aliases: Vec<String>,
    pub primary_muscles: Vec<String>,
    pub primary_muscle_labels: Vec<String>,
    pub secondary_muscles: Vec<String>,
    pub secondary_muscle_labels: Vec<String>,
    pub equipment: String,
    pub equipment_label: String,
    pub category: String,
    pub category_label: String,
    pub level: String,
    pub level_label: String,
    pub instructions: Vec<String>,
}

/// Result of `ext_vm_exercises_search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExerciseSearchResultDto {
    pub total: usize,
    pub locale: String,
    pub muscles: Vec<ExerciseMuscleGroupDto>,
    pub items: Vec<ExerciseItemDto>,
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

fn builtin_name(id: &str, title_pl: &str, title_en: &str, locale: &str) -> String {
    match locale {
        "pl" => title_pl.to_owned(),
        "de" => match id {
            "silownia" => "Training".to_owned(),
            "asystent" => "KI-Assistent".to_owned(),
            "nawyki" => "Gewohnheiten".to_owned(),
            "fiszki" => "Lernkarten".to_owned(),
            _ => title_en.to_owned(),
        },
        _ => title_en.to_owned(),
    }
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
            "FSRS-6 Karteikarten-Wiederholung aus Notizbuch-Seiten.".to_owned()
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
// Per-call capture buffer wired to `NotebookHost` callbacks
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct CallCapture {
    logs: Vec<String>,
    mutated_paths: Vec<String>,
    notices: Vec<String>,
    last_timer: Option<ExtTimerDto>,
}

impl CallCapture {
    fn reset_call(&mut self) {
        self.logs.clear();
        self.mutated_paths.clear();
        self.notices.clear();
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
// Vault-scoped sandboxed Luau VM Session (runs on worker thread or unit tests)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct LoadedExtensionMeta {
    id: String,
    name: String,
    description: String,
    builtin: bool,
    permissions: Vec<String>,
    path: Option<String>,
    errors: Vec<String>,
}

struct VmSession {
    vault_root: String,
    locale: String,
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    engine: Engine,
    wasm_engine: WasmEngine,
    capture: Rc<RefCell<CallCapture>>,
    meta: Vec<LoadedExtensionMeta>,
    last_view_params: ViewParamsCache,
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

fn index_vault_files(vault: &mut Vault, index: &mut VaultIndex) {
    let all_files = vault.files();
    let mut active_paths: HashSet<String> = HashSet::with_capacity(all_files.len());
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
            }
        } else if !index.contains(&stat.path) {
            index.update(&stat.path, "");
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
        }
    }
    index.end_batch(Links::AtEnd);
}

impl VmSession {
    fn open(vault_root: &str, locale: &str) -> Result<Self, String> {
        let root_path = validate_root(vault_root)?;
        let root_norm = normalize_root_str(&root_path.to_string_lossy());
        let lang = normalize_locale(Some(locale));

        let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
        let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
        let mut vault_raw = Vault::new(&root_norm, "", fs, clock);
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

        let mut host_raw = NotebookHost::new(
            Rc::clone(&vault),
            Rc::clone(&index),
            HostOptions {
                language: lang.clone(),
                ui_language: lang.clone(),
                update_index: true,
                max_blocks: 20_000,
                dry_run: false,
                ..HostOptions::default()
            },
        );
        {
            let cap = Rc::clone(&capture);
            host_raw.on_log = Some(Box::new(move |ext, msg| {
                cap.borrow_mut().push_log(ext, msg);
            }));
        }
        {
            let cap = Rc::clone(&capture);
            host_raw.on_written = Some(Box::new(move |_ext, path| {
                cap.borrow_mut().push_mutated(path);
            }));
        }
        {
            let cap = Rc::clone(&capture);
            host_raw.on_extension_timer = Some(Box::new(move |ext, spec| {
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
            host_raw.on_timer = Some(Box::new(move |ext, seconds, label| {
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
            let cap = Rc::clone(&capture);
            host_raw.on_notify = Some(Box::new(move |_ext, spec| {
                let msg = if spec.title.is_empty() {
                    spec.text.clone()
                } else {
                    format!("{}: {}", spec.title, spec.text)
                };
                cap.borrow_mut().notices.push(msg);
                Ok(())
            }));
        }

        let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(host_raw));
        let engine = Engine::new();
        engine.start(Rc::clone(&host), DEFAULT_VM_LIMITS)?;
        let wasm_engine = WasmEngine::new();
        wasm_engine.start(host, WasmLimits::default())?;

        let mut session = Self {
            vault_root: root_norm,
            locale: lang,
            vault,
            index,
            engine,
            wasm_engine,
            capture,
            meta: Vec::new(),
            last_view_params: HashMap::new(),
        };
        session.load_all_extensions();
        Ok(session)
    }

    fn sync_from_disk(&mut self) {
        let mut vault = self.vault.borrow_mut();
        if vault.open().is_ok() {
            let mut index = self.index.borrow_mut();
            index_vault_files(&mut vault, &mut index);
            let _ = vault.take_events();
        }
    }

    fn load_all_extensions(&mut self) {
        self.meta.clear();
        self.capture.borrow_mut().reset_call();

        // Hidden sandboxed environment for the Interactive Luau Console.
        let console_ext = Extension::new(CONSOLE_EXT_ID, "")
            .permissions(["write"])
            .named("console");
        let _ = self.engine.load(&console_ext);

        // Scan special-folder WASM plugin notes (`Plugins/` / `Wtyczki/` / `Erweiterungen/`)
        // and vault Luau extension pages so built-in overrides (shadow pages) are detected.
        let mut wasm_pages: Vec<brulion_wasm_plugins::WasmPluginPage> = Vec::new();
        let mut wasm_builtin_overrides: HashMap<String, brulion_wasm_plugins::WasmPluginPage> =
            HashMap::new();
        let mut page_extensions: Vec<brulion_extensions::pageextension::PageExtension> = Vec::new();
        let mut builtin_overrides: HashMap<
            String,
            brulion_extensions::pageextension::PageExtension,
        > = HashMap::new();
        {
            let idx = self.index.borrow();
            let paths = idx.paths();
            for shared in paths.iter() {
                let path = shared.as_ref();
                let Some(note) = idx.note(path) else {
                    continue;
                };
                let content = idx
                    .content(path)
                    .map(|c| c.as_ref().to_owned())
                    .unwrap_or_default();
                if is_wasm_plugin_page(path, note, &content) {
                    let wp = read_wasm_plugin_page(path, note, &content);
                    let overrides = if !wp.overrides.is_empty() {
                        builtin_for(&wp.overrides)
                    } else {
                        builtin_for(&wp.id)
                    };
                    if !overrides.is_empty() {
                        wasm_builtin_overrides.insert(overrides, wp);
                    } else {
                        wasm_pages.push(wp);
                    }
                    continue;
                }
                if !is_property_extension_page(note) {
                    continue;
                }
                let code_info = extension_code(&content);
                if !is_extension_page(note) && code_info.blocks == 0 {
                    continue;
                }
                let page_ext = read_page_extension(path, note, &content);
                let overrides = if !page_ext.overrides.is_empty() {
                    builtin_for(&page_ext.overrides)
                } else {
                    builtin_for(&page_ext.id)
                };
                if !overrides.is_empty() && page_ext.blocks > 0 {
                    builtin_overrides.insert(overrides, page_ext);
                } else {
                    page_extensions.push(page_ext);
                }
            }
        }

        let mut loaded_ids: HashSet<String> = HashSet::new();

        // 1. Load all 4 built-in plugins (silownia, asystent, nawyki, fiszki):
        //    prefer WASM built-in plugins (or special-folder WASM shadow notes), falling back
        //    to Luau if overridden by a Luau page or when no compiled `.wasm` binary is embedded.
        for builtin in builtin_extensions() {
            let id = builtin.extension.id.clone();
            loaded_ids.insert(id.clone());
            let name = builtin_name(&id, builtin.title_pl, builtin.title_en, &self.locale);
            let mut description = builtin_description(&id, &self.locale);
            let mut errors = Vec::new();
            let mut path = None;
            let permissions: Vec<String>;

            let load_result = if let Some(wp) = wasm_builtin_overrides.remove(&id) {
                if !wp.description.is_empty() {
                    description = wp.description.clone();
                }
                path = Some(wp.path.clone());
                permissions = wp.permissions.clone();
                errors.extend(wp.problems.clone());
                let bytes = match &wp.payload {
                    WasmPayloadSource::Embedded { bytes, .. } => Some(bytes.clone()),
                    WasmPayloadSource::CompanionFile(rel) => {
                        self.vault.borrow_mut().read_binary(rel)
                    }
                    WasmPayloadSource::Missing => None,
                };
                if let Some(bytes) = bytes {
                    let mut plugin = WasmPlugin::new(id.clone(), bytes)
                        .named(name.clone())
                        .permissions(permissions.clone());
                    plugin.data = builtin.extension.data.clone();
                    self.wasm_engine.load(&plugin)
                } else {
                    CallResult {
                        status: Status::Error,
                        value: Variant::Null,
                        error: format!("{name}: missing WASM binary payload"),
                        call: 0,
                    }
                }
            } else if let Some(override_page) = builtin_overrides.remove(&id) {
                let mut ext = override_page.extension();
                ext.id = id.clone();
                ext.data = builtin.extension.data.clone();
                if !override_page.description.is_empty() {
                    description = override_page.description.clone();
                }
                path = Some(override_page.path.clone());
                permissions = ext.permissions.clone();
                errors.extend(override_page.problems.clone());
                self.engine.load(&ext)
            } else if let Some(mut wasm_builtin) = builtin_wasm_plugin(&id) {
                wasm_builtin.name = name.clone();
                permissions = wasm_builtin.permissions.clone();
                self.wasm_engine.load(&wasm_builtin)
            } else {
                permissions = builtin.extension.permissions.clone();
                self.engine.load(&builtin.extension)
            };

            if !load_result.ok() && !load_result.error.is_empty() {
                errors.push(load_result.error);
            }
            self.meta.push(LoadedExtensionMeta {
                id,
                name,
                description,
                builtin: true,
                permissions,
                path,
                errors,
            });
        }

        // 1b. Load user WASM plugin notes from the special folder (`Plugins/` / `Wtyczki/`).
        for wp in wasm_pages {
            let mut id = wp.id.clone();
            if loaded_ids.contains(&id) {
                id = format!("wasm-{id}");
            }
            if !loaded_ids.insert(id.clone()) {
                continue;
            }
            let mut errors = wp.problems.clone();
            let bytes = match &wp.payload {
                WasmPayloadSource::Embedded { bytes, .. } => Some(bytes.clone()),
                WasmPayloadSource::CompanionFile(rel) => self.vault.borrow_mut().read_binary(rel),
                WasmPayloadSource::Missing => None,
            };
            if let Some(bytes) = bytes {
                let plugin = WasmPlugin::new(id.clone(), bytes)
                    .named(wp.title.clone())
                    .permissions(wp.permissions.clone());
                let r = self.wasm_engine.load(&plugin);
                if !r.ok() && !r.error.is_empty() {
                    errors.push(r.error);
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
            self.meta.push(LoadedExtensionMeta {
                id,
                name: wp.title,
                description,
                builtin: false,
                permissions: wp.permissions,
                path: Some(wp.path),
                errors,
            });
        }

        // 2. Load vault Markdown extension pages (`tags: [extension]` / `extension::`).
        for page in page_extensions {
            let mut id = page.id.clone();
            if loaded_ids.contains(&id) {
                id = format!("page-{id}");
            }
            if !loaded_ids.insert(id.clone()) {
                continue;
            }
            let mut errors = page.problems.clone();
            let mut ext = page.extension();
            ext.id = id.clone();
            if page.blocks > 0 {
                let r = self.engine.load(&ext);
                if !r.ok() && !r.error.is_empty() {
                    errors.push(r.error);
                }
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
            self.meta.push(LoadedExtensionMeta {
                id,
                name: page.title,
                description,
                builtin: false,
                permissions: page.permissions,
                path: Some(page.path),
                errors,
            });
        }

        // 3. Load standalone user `.luau` files stored in the vault.
        let luau_files: Vec<String> = {
            let vault = self.vault.borrow();
            vault
                .files()
                .into_iter()
                .filter(|f| {
                    !f.is_dir
                        && !vault_paths::is_ignored(&f.path)
                        && !vault_paths::is_conflict_copy(&f.path)
                        && f.path.to_ascii_lowercase().ends_with(".luau")
                })
                .map(|f| f.path)
                .collect()
        };
        for path in luau_files {
            let source = self.vault.borrow_mut().read_text(&path).unwrap_or_default();
            let file_name = path.rsplit('/').next().unwrap_or(&path);
            let stem = file_name
                .strip_suffix(".luau")
                .or_else(|| file_name.strip_suffix(".LUAU"))
                .unwrap_or(file_name);
            let mut id = extension_id(stem);
            if loaded_ids.contains(&id) {
                id = format!("file-{id}");
            }
            if !loaded_ids.insert(id.clone()) {
                continue;
            }
            let permissions = parse_luau_file_permissions(&source);
            let desc = parse_luau_file_description(&source);
            let ext = Extension::new(id.clone(), source)
                .permissions(permissions.clone())
                .named(stem.to_owned());
            let mut errors = Vec::new();
            let r = self.engine.load(&ext);
            if !r.ok() && !r.error.is_empty() {
                errors.push(r.error);
            }
            self.meta.push(LoadedExtensionMeta {
                id,
                name: stem.to_owned(),
                description: if desc.is_empty() {
                    format!("Luau script ({path})")
                } else {
                    desc
                },
                builtin: false,
                permissions,
                path: Some(path),
                errors,
            });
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

    fn list_dto(&self, enabled_map: &EnabledMap) -> ExtVmListDto {
        let all_commands = self.all_commands();
        let all_views = self.all_views();

        let extensions = self
            .meta
            .iter()
            .map(|m| {
                let commands: Vec<ExtensionCommandRefDto> = all_commands
                    .iter()
                    .filter(|c| c.extension == m.id)
                    .map(|c| ExtensionCommandRefDto {
                        id: c.name.clone(),
                        label: c.label.clone(),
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

                let enabled = enabled_map
                    .get(&m.id)
                    .or_else(|| {
                        m.path
                            .as_ref()
                            .and_then(|p| enabled_map.get(&format!("page:{p}")))
                    })
                    .copied()
                    .unwrap_or(true);

                ExtensionRuntimeDto {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    description: m.description.clone(),
                    builtin: m.builtin,
                    enabled,
                    permissions: m.permissions.clone(),
                    path: m.path.clone(),
                    commands,
                    views,
                    errors: m.errors.clone(),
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
        self.capture.borrow_mut().reset_call();

        let ext_id = extension_id.trim();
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
        let (logs, timer) = {
            let cap = self.capture.borrow();
            (cap.logs.clone(), cap.last_timer.clone())
        };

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

        ExtViewResultDto {
            extension_id: ext_id.to_owned(),
            view_id,
            title,
            root,
            logs,
            elapsed_ms: elapsed_ms_since(started),
            timer,
            error: None,
        }
    }

    fn dispatch_action(
        &mut self,
        extension_id: &str,
        requested_view: Option<&str>,
        action_id: &str,
        payload: Option<&JsonValue>,
        form_state: Option<&JsonValue>,
    ) -> ExtActionResultDto {
        self.capture.borrow_mut().reset_call();

        let ext_id = extension_id.trim();
        let all_views = self.all_views();
        let Some(view_id) = resolve_view_id(ext_id, requested_view, &all_views) else {
            let view = self.render_view(ext_id, requested_view, None);
            let err = format!("No view registered for extension \"{ext_id}\"");
            return ExtActionResultDto {
                ok: false,
                view,
                toast: None,
                toast_tone: None,
                mutated_paths: Vec::new(),
                open_page: None,
                error: Some(err),
            };
        };

        let mut args = VariantMap::new();
        json_object_into_variant_map(form_state, &mut args);
        json_object_into_variant_map(payload, &mut args);

        let is_wasm = self.wasm_engine.is_loaded(ext_id);
        let mut result = if is_wasm {
            self.wasm_engine
                .act(ext_id, &view_id, action_id.trim(), &args)
        } else {
            self.engine.act(ext_id, &view_id, action_id.trim(), &args)
        };
        result = self.resolve_or_cancel_suspended(result, &args, is_wasm);

        let (mut action_logs, mutated_paths, notices) = {
            let cap = self.capture.borrow();
            (
                cap.logs.clone(),
                cap.mutated_paths.clone(),
                cap.notices.clone(),
            )
        };

        let feedback = extract_action_feedback(&result, &notices);
        let action_error = if result.ok() {
            None
        } else if result.error.is_empty() {
            Some(format!("Action failed: {}", result.status.name()))
        } else {
            Some(result.error.clone())
        };

        // Re-render freshly using cached params for this view so UI reflects new vault & VM state.
        let cached_params = self
            .last_view_params
            .get(&(ext_id.to_owned(), view_id.clone()))
            .map(variant_map_to_serde_json);
        let mut rendered = self.render_view(ext_id, Some(&view_id), cached_params.as_ref());
        action_logs.extend(rendered.logs);
        rendered.logs = action_logs;

        ExtActionResultDto {
            ok: action_error.is_none(),
            view: rendered,
            toast: feedback.toast,
            toast_tone: feedback.toast_tone,
            mutated_paths,
            open_page: feedback.open_page,
            error: action_error,
        }
    }

    fn run_command(
        &mut self,
        extension_id: &str,
        command_id: &str,
        args_json: Option<&JsonValue>,
    ) -> ExtCommandResultDto {
        let started = Instant::now();
        self.capture.borrow_mut().reset_call();

        let ext_id = extension_id.trim();
        let cmd_id = command_id.trim();

        let mut arg_map = VariantMap::new();
        json_object_into_variant_map(args_json, &mut arg_map);

        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(""));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert("args".into(), Variant::Map(arg_map.clone()));

        let is_wasm = self.wasm_engine.is_loaded(ext_id);
        let mut result = if is_wasm {
            self.wasm_engine.run_command(ext_id, cmd_id, &ctx)
        } else {
            self.engine.run_command(ext_id, cmd_id, &ctx)
        };
        result = self.resolve_or_cancel_suspended(result, &arg_map, is_wasm);

        let (logs, mutated_paths, notices) = {
            let cap = self.capture.borrow();
            (
                cap.logs.clone(),
                cap.mutated_paths.clone(),
                cap.notices.clone(),
            )
        };

        let feedback = extract_action_feedback(&result, &notices);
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
            Some(format!("Command failed: {}", result.status.name()))
        } else {
            Some(result.error)
        };

        ExtCommandResultDto {
            ok,
            output,
            value,
            logs,
            toast: feedback.toast,
            mutated_paths,
            elapsed_ms: elapsed_ms_since(started),
            error,
        }
    }

    fn eval_console(&mut self, code: &str, extension_id: Option<&str>) -> ExtConsoleResultDto {
        let started = Instant::now();
        self.capture.borrow_mut().reset_call();

        let target = extension_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(CONSOLE_EXT_ID);

        if !self.engine.is_loaded(target) {
            return ExtConsoleResultDto {
                ok: false,
                status: Status::NotFound.name().to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: elapsed_ms_since(started),
                mutated_paths: Vec::new(),
                error: Some(format!("Extension \"{target}\" is not loaded in the VM.")),
            };
        }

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

        let (logs, mutated_paths) = {
            let cap = self.capture.borrow();
            (cap.logs.clone(), cap.mutated_paths.clone())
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

        ExtConsoleResultDto {
            ok,
            status: result.status.name().to_owned(),
            output,
            value,
            logs,
            elapsed_ms: elapsed_ms_since(started),
            mutated_paths,
            error,
        }
    }

    fn resolve_or_cancel_suspended(
        &self,
        mut result: CallResult,
        args: &VariantMap,
        is_wasm: bool,
    ) -> CallResult {
        let resume = |call: i64, ans: &Variant| -> CallResult {
            if is_wasm {
                self.wasm_engine.resume_call(call, ans)
            } else {
                self.engine.resume_call(call, ans)
            }
        };
        let cancel = |call: i64| {
            if is_wasm {
                self.wasm_engine.cancel_call(call);
            } else {
                self.engine.cancel_call(call);
            }
        };
        let mut steps = 0;
        while result.status == Status::Suspended && steps < 4 {
            steps += 1;
            let kind = result.value.get("kind").to_qstring();
            if kind == "choose" {
                let options = result.value.get("options").to_list();
                let explicit = args
                    .get("choice")
                    .or_else(|| args.get("plan"))
                    .or_else(|| args.get("answer"))
                    .map(Variant::to_qstring)
                    .filter(|s| !s.is_empty());
                if let Some(choice) = explicit {
                    result = resume(result.call, &vtext(choice));
                    continue;
                }
                if options.len() == 1 {
                    result = resume(result.call, &options[0]);
                    continue;
                }
                cancel(result.call);
                let prompt = result.value.get("prompt").to_qstring();
                let labels: Vec<String> = options.iter().map(Variant::to_qstring).collect();
                return CallResult {
                    status: Status::Ok,
                    value: vtext(format!("{prompt}: {}", labels.join(", "))),
                    error: String::new(),
                    call: 0,
                };
            }
            if kind == "ask"
                && let Some(answer) = args.get("answer").or_else(|| args.get("value"))
                && !answer.is_null()
            {
                result = resume(result.call, answer);
                continue;
            }
            if kind == "form"
                && let Some(answer @ Variant::Map(_)) = args.get("form")
            {
                result = resume(result.call, answer);
                continue;
            }
            cancel(result.call);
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
        if result.status == Status::Suspended {
            cancel(result.call);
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
        self.sync_from_disk();
        let ext_id = extension_id.trim();
        let name = macro_name.trim();
        let is_wasm = self.wasm_engine.is_loaded(ext_id);
        if !is_wasm && !self.engine.is_loaded(ext_id) {
            return ExtMacroEvalResultDto {
                ok: false,
                text: String::new(),
                state: "unknown".to_owned(),
                error: Some(format!("Extension '{ext_id}' is not loaded in the VM.")),
            };
        }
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
        let result = if is_wasm {
            self.wasm_engine.run_macro(ext_id, name, &ctx, Some(2_000))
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

    fn answer_suspended_question(
        &mut self,
        call_id: i64,
        is_wasm: bool,
        cancelled: bool,
        answer_json: Option<&JsonValue>,
    ) -> ExtCommandResultDto {
        let started = Instant::now();
        self.capture.borrow_mut().reset_call();
        if cancelled {
            if is_wasm {
                self.wasm_engine.cancel_call(call_id);
            } else {
                self.engine.cancel_call(call_id);
            }
            return ExtCommandResultDto {
                ok: true,
                output: "Cancelled".to_owned(),
                value: JsonValue::Null,
                logs: Vec::new(),
                toast: None,
                mutated_paths: Vec::new(),
                elapsed_ms: elapsed_ms_since(started),
                error: None,
            };
        }
        let ans_var = answer_json
            .map(serde_json_to_variant)
            .unwrap_or(Variant::Null);
        let result = if is_wasm {
            self.wasm_engine.resume_call(call_id, &ans_var)
        } else {
            self.engine.resume_call(call_id, &ans_var)
        };
        let capture = self.capture.borrow();
        let mutated_paths = capture.mutated_paths.clone();
        let logs = capture.logs.clone();
        let feedback = extract_action_feedback(&result, &capture.notices);
        drop(capture);
        if result.status == Status::Ok {
            ExtCommandResultDto {
                ok: true,
                output: format_variant_output(&result.value),
                value: variant_to_serde_json(&result.value),
                logs,
                toast: feedback.toast,
                mutated_paths,
                elapsed_ms: elapsed_ms_since(started),
                error: None,
            }
        } else {
            ExtCommandResultDto {
                ok: false,
                output: String::new(),
                value: JsonValue::Null,
                logs,
                toast: feedback.toast,
                mutated_paths,
                elapsed_ms: elapsed_ms_since(started),
                error: Some(if result.error.is_empty() {
                    "Suspended call could not be resumed.".to_owned()
                } else {
                    result.error
                }),
            }
        }
    }
}

struct ActionFeedback {
    toast: Option<String>,
    toast_tone: Option<String>,
    open_page: Option<String>,
}

fn extract_action_feedback(result: &CallResult, notices: &[String]) -> ActionFeedback {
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
    if let Some(first) = notices.first() {
        return ActionFeedback {
            toast: Some(first.clone()),
            toast_tone: Some("neutral".to_owned()),
            open_page: None,
        };
    }
    ActionFeedback {
        toast: None,
        toast_tone: None,
        open_page: None,
    }
}

// ---------------------------------------------------------------------------
// Dedicated VM Worker Actor (Send + Sync Tauri Managed State)
// ---------------------------------------------------------------------------

enum WorkerCommand {
    List {
        vault_root: Option<String>,
        locale: String,
        enabled_map: EnabledMap,
        reply: mpsc::Sender<Result<ExtVmListDto, String>>,
    },
    RenderView {
        vault_root: String,
        locale: String,
        extension_id: String,
        view_id: Option<String>,
        params: Option<JsonValue>,
        reply: mpsc::Sender<Result<ExtViewResultDto, String>>,
    },
    DispatchAction {
        vault_root: String,
        locale: String,
        extension_id: String,
        view_id: Option<String>,
        action_id: String,
        payload: Option<JsonValue>,
        form_state: Option<JsonValue>,
        reply: mpsc::Sender<Result<ExtActionResultDto, String>>,
    },
    RunCommand {
        vault_root: String,
        locale: String,
        extension_id: String,
        command_id: String,
        args: Option<JsonValue>,
        reply: mpsc::Sender<Result<ExtCommandResultDto, String>>,
    },
    EvalConsole {
        vault_root: String,
        locale: String,
        code: String,
        extension_id: Option<String>,
        reply: mpsc::Sender<Result<ExtConsoleResultDto, String>>,
    },
    EvalMacro {
        vault_root: String,
        locale: String,
        extension_id: String,
        macro_name: String,
        arguments: String,
        page_path: Option<String>,
        reply: mpsc::Sender<Result<ExtMacroEvalResultDto, String>>,
    },
    AnswerQuestion {
        vault_root: String,
        locale: String,
        call_id: i64,
        is_wasm: bool,
        cancelled: bool,
        answer: Option<JsonValue>,
        reply: mpsc::Sender<Result<ExtCommandResultDto, String>>,
    },
}

fn ensure_session<'a>(
    slot: &'a mut Option<VmSession>,
    vault_root: &str,
    locale: &str,
    force_reload: bool,
) -> Result<&'a mut VmSession, String> {
    let norm_root = normalize_root_str(vault_root);
    let norm_locale = normalize_locale(Some(locale));
    let needs_open = force_reload
        || slot
            .as_ref()
            .is_none_or(|s| s.vault_root != norm_root || s.locale != norm_locale);
    if needs_open {
        *slot = Some(VmSession::open(&norm_root, &norm_locale)?);
    } else if let Some(existing) = slot.as_mut() {
        existing.sync_from_disk();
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
            let enabled = enabled_map.get(&id).copied().unwrap_or(true);
            ExtensionRuntimeDto {
                name: builtin_name(&id, b.title_pl, b.title_en, &lang),
                description: builtin_description(&id, &lang),
                builtin: true,
                enabled,
                permissions: b.extension.permissions,
                path: None,
                commands: Vec::new(),
                views: Vec::new(),
                errors: Vec::new(),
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

fn vm_worker_loop(rx: mpsc::Receiver<WorkerCommand>) {
    let mut session: Option<VmSession> = None;

    while let Ok(cmd) = rx.recv() {
        match cmd {
            WorkerCommand::List {
                vault_root,
                locale,
                enabled_map,
                reply,
            } => {
                let res = match vault_root {
                    Some(root) => ensure_session(&mut session, &root, &locale, true)
                        .map(|s| s.list_dto(&enabled_map)),
                    None => {
                        session = None;
                        Ok(list_without_vault(&locale, &enabled_map))
                    }
                };
                let _ = reply.send(res);
            }
            WorkerCommand::RenderView {
                vault_root,
                locale,
                extension_id,
                view_id,
                params,
                reply,
            } => {
                let res = ensure_session(&mut session, &vault_root, &locale, false)
                    .map(|s| s.render_view(&extension_id, view_id.as_deref(), params.as_ref()));
                let _ = reply.send(res);
            }
            WorkerCommand::DispatchAction {
                vault_root,
                locale,
                extension_id,
                view_id,
                action_id,
                payload,
                form_state,
                reply,
            } => {
                let res = ensure_session(&mut session, &vault_root, &locale, false).map(|s| {
                    s.dispatch_action(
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
                vault_root,
                locale,
                extension_id,
                command_id,
                args,
                reply,
            } => {
                let res = ensure_session(&mut session, &vault_root, &locale, false)
                    .map(|s| s.run_command(&extension_id, &command_id, args.as_ref()));
                let _ = reply.send(res);
            }
            WorkerCommand::EvalConsole {
                vault_root,
                locale,
                code,
                extension_id,
                reply,
            } => {
                let res = ensure_session(&mut session, &vault_root, &locale, false)
                    .map(|s| s.eval_console(&code, extension_id.as_deref()));
                let _ = reply.send(res);
            }
            WorkerCommand::EvalMacro {
                vault_root,
                locale,
                extension_id,
                macro_name,
                arguments,
                page_path,
                reply,
            } => {
                let res = ensure_session(&mut session, &vault_root, &locale, false).map(|s| {
                    s.eval_macro(&extension_id, &macro_name, &arguments, page_path.as_deref())
                });
                let _ = reply.send(res);
            }
            WorkerCommand::AnswerQuestion {
                vault_root,
                locale,
                call_id,
                is_wasm,
                cancelled,
                answer,
                reply,
            } => {
                let res = ensure_session(&mut session, &vault_root, &locale, false).map(|s| {
                    s.answer_suspended_question(call_id, is_wasm, cancelled, answer.as_ref())
                });
                let _ = reply.send(res);
            }
        }
    }
}

/// Thread-safe handle to the lazily spawned sandboxed Luau VM worker thread.
pub struct ExtensionsVmRuntime {
    sender: Mutex<Option<mpsc::Sender<WorkerCommand>>>,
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
        }
    }

    fn send(&self, cmd: WorkerCommand) -> Result<(), String> {
        let mut guard = self.sender.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.as_ref() {
            match tx.send(cmd) {
                Ok(()) => return Ok(()),
                Err(mpsc::SendError(returned)) => {
                    *guard = None;
                    let tx = spawn_vm_worker()?;
                    tx.send(returned)
                        .map_err(|_| "Luau VM worker failed to accept request".to_owned())?;
                    *guard = Some(tx);
                    return Ok(());
                }
            }
        }
        let tx = spawn_vm_worker()?;
        tx.send(cmd)
            .map_err(|_| "Luau VM worker failed to accept request".to_owned())?;
        *guard = Some(tx);
        Ok(())
    }
}

fn spawn_vm_worker() -> Result<mpsc::Sender<WorkerCommand>, String> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("brulion-luau-vm".to_owned())
        .spawn(move || vm_worker_loop(rx))
        .map_err(|e| format!("Cannot spawn Luau VM worker thread: {e}"))?;
    Ok(tx)
}

// ---------------------------------------------------------------------------
// Offline Gym Log Exercise Catalog (`exercises.json` + PL/EN instructions)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
struct RawLocalizedLabel {
    #[serde(default)]
    pl: String,
    #[serde(default)]
    en: String,
    #[serde(default)]
    names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawExerciseEntry {
    id: String,
    #[serde(default)]
    pl: String,
    #[serde(default)]
    en: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    primary: Vec<String>,
    #[serde(default)]
    secondary: Vec<String>,
    #[serde(default)]
    equipment: Option<String>,
    #[serde(default)]
    category: String,
    #[serde(default)]
    level: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct RawExerciseCatalog {
    #[serde(default)]
    muscles: BTreeMap<String, RawLocalizedLabel>,
    #[serde(default)]
    equipment: BTreeMap<String, RawLocalizedLabel>,
    #[serde(default)]
    categories: BTreeMap<String, RawLocalizedLabel>,
    #[serde(default)]
    levels: BTreeMap<String, RawLocalizedLabel>,
    #[serde(default)]
    exercises: Vec<RawExerciseEntry>,
}

#[derive(Debug)]
struct IndexedExercise {
    entry: RawExerciseEntry,
    folded_id: String,
    folded_pl: String,
    folded_en: String,
    folded_aliases: Vec<String>,
    folded_extra: String,
}

#[derive(Debug)]
struct ExerciseCatalog {
    muscles: BTreeMap<String, RawLocalizedLabel>,
    equipment: BTreeMap<String, RawLocalizedLabel>,
    categories: BTreeMap<String, RawLocalizedLabel>,
    levels: BTreeMap<String, RawLocalizedLabel>,
    muscle_counts: HashMap<String, usize>,
    exercises: Vec<IndexedExercise>,
    instructions_en: ExerciseInstructionsMap,
    instructions_pl: ExerciseInstructionsMap,
}

static EXERCISE_CATALOG: OnceLock<ExerciseCatalog> = OnceLock::new();

fn embedded_data_text(
    data: &BTreeMap<String, DataValue>,
    key: &str,
) -> std::borrow::Cow<'static, str> {
    data.get(key)
        .and_then(DataValue::embedded_text)
        .unwrap_or(std::borrow::Cow::Borrowed(""))
}

fn load_exercise_catalog() -> &'static ExerciseCatalog {
    EXERCISE_CATALOG.get_or_init(|| {
        let gym = builtin_extension("silownia");
        let exercises_raw = embedded_data_text(&gym.data, "exercises");
        let instr_en_raw = embedded_data_text(&gym.data, "instructions");
        let instr_pl_raw = embedded_data_text(&gym.data, "instructions-pl");

        let parsed: RawExerciseCatalog = serde_json::from_str(&exercises_raw).unwrap_or_default();
        let instructions_en: ExerciseInstructionsMap =
            serde_json::from_str(&instr_en_raw).unwrap_or_default();
        let instructions_pl: ExerciseInstructionsMap =
            serde_json::from_str(&instr_pl_raw).unwrap_or_default();

        let mut muscle_counts: HashMap<String, usize> = HashMap::new();
        let mut exercises = Vec::with_capacity(parsed.exercises.len());

        for entry in parsed.exercises {
            for m in &entry.primary {
                *muscle_counts.entry(m.clone()).or_insert(0) += 1;
            }
            let mut extra_parts: Vec<String> = Vec::new();
            for m in entry.primary.iter().chain(entry.secondary.iter()) {
                extra_parts.push(m.clone());
                if let Some(info) = parsed.muscles.get(m) {
                    extra_parts.push(info.pl.clone());
                    extra_parts.push(info.en.clone());
                    extra_parts.extend(info.names.iter().cloned());
                }
            }
            if let Some(eq) = entry.equipment.as_deref() {
                extra_parts.push(eq.to_owned());
                if let Some(info) = parsed.equipment.get(eq) {
                    extra_parts.push(info.pl.clone());
                    extra_parts.push(info.en.clone());
                }
            }
            if !entry.category.is_empty() {
                extra_parts.push(entry.category.clone());
                if let Some(info) = parsed.categories.get(&entry.category) {
                    extra_parts.push(info.pl.clone());
                    extra_parts.push(info.en.clone());
                }
            }

            let folded_id = fold_key(&entry.id);
            let folded_pl = fold_key(&entry.pl);
            let folded_en = fold_key(&entry.en);
            let folded_aliases = entry.aliases.iter().map(|a| fold_key(a)).collect();
            let folded_extra = fold_key(&extra_parts.join(" "));

            exercises.push(IndexedExercise {
                entry,
                folded_id,
                folded_pl,
                folded_en,
                folded_aliases,
                folded_extra,
            });
        }

        ExerciseCatalog {
            muscles: parsed.muscles,
            equipment: parsed.equipment,
            categories: parsed.categories,
            levels: parsed.levels,
            muscle_counts,
            exercises,
            instructions_en,
            instructions_pl,
        }
    })
}

fn localized_map_label(
    table: &BTreeMap<String, RawLocalizedLabel>,
    key: &str,
    locale: &str,
) -> String {
    match table.get(key) {
        Some(entry) => {
            if locale == "pl" && !entry.pl.is_empty() {
                entry.pl.clone()
            } else if !entry.en.is_empty() {
                entry.en.clone()
            } else {
                key.to_owned()
            }
        }
        None => key.to_owned(),
    }
}

fn resolve_muscle_filter(catalog: &ExerciseCatalog, raw: &str) -> Option<String> {
    let folded = fold_key(raw.trim());
    if folded.is_empty() {
        return None;
    }
    for (id, info) in &catalog.muscles {
        if fold_key(id) == folded
            || fold_key(&info.pl) == folded
            || fold_key(&info.en) == folded
            || info.names.iter().any(|n| fold_key(n) == folded)
        {
            return Some(id.clone());
        }
    }
    Some(folded)
}

/// Pure offline search across the bundled Gym Log exercise catalog (`exercises.json` + localized
/// instructions).
pub fn search_exercises(
    query: Option<&str>,
    muscle_group: Option<&str>,
    locale: Option<&str>,
    limit: Option<usize>,
) -> ExerciseSearchResultDto {
    let catalog = load_exercise_catalog();
    let lang = normalize_locale(locale);
    let max_items = limit
        .unwrap_or(DEFAULT_EXERCISES_LIMIT)
        .clamp(1, MAX_EXERCISES_LIMIT);

    let muscle_filter = muscle_group.and_then(|m| resolve_muscle_filter(catalog, m));
    let query_tokens: Vec<String> = query
        .unwrap_or_default()
        .split_whitespace()
        .map(fold_key)
        .filter(|t| !t.is_empty())
        .collect();
    let query_folded = query_tokens.join(" ");

    let mut ranked: Vec<(u8, usize, &IndexedExercise)> = Vec::new();
    for (idx, ex) in catalog.exercises.iter().enumerate() {
        if let Some(mf) = muscle_filter.as_deref() {
            let matches_muscle = ex.entry.primary.iter().any(|m| fold_key(m) == mf)
                || ex.entry.secondary.iter().any(|m| fold_key(m) == mf);
            if !matches_muscle {
                continue;
            }
        }

        if query_tokens.is_empty() {
            ranked.push((3, idx, ex));
            continue;
        }

        let exact = ex.folded_id == query_folded
            || ex.folded_pl == query_folded
            || ex.folded_en == query_folded
            || ex.folded_aliases.iter().any(|a| a == &query_folded);
        if exact {
            ranked.push((0, idx, ex));
            continue;
        }

        let prefix = ex.folded_pl.starts_with(query_folded.as_str())
            || ex.folded_en.starts_with(query_folded.as_str())
            || ex
                .folded_aliases
                .iter()
                .any(|a| a.starts_with(query_folded.as_str()));
        if prefix {
            ranked.push((1, idx, ex));
            continue;
        }

        let name_match = query_tokens.iter().all(|tok| {
            let needle = tok.as_str();
            ex.folded_id.contains(needle)
                || ex.folded_pl.contains(needle)
                || ex.folded_en.contains(needle)
                || ex.folded_aliases.iter().any(|a| a.contains(needle))
        });
        if name_match {
            ranked.push((2, idx, ex));
            continue;
        }

        let any_match = query_tokens.iter().all(|tok| {
            let needle = tok.as_str();
            ex.folded_id.contains(needle)
                || ex.folded_pl.contains(needle)
                || ex.folded_en.contains(needle)
                || ex.folded_aliases.iter().any(|a| a.contains(needle))
                || ex.folded_extra.contains(needle)
        });
        if any_match {
            ranked.push((3, idx, ex));
        }
    }

    ranked.sort_by_key(|(rank, idx, _)| (*rank, *idx));
    let total = ranked.len();

    let items: Vec<ExerciseItemDto> = ranked
        .into_iter()
        .take(max_items)
        .map(|(_, _, ex)| {
            let e = &ex.entry;
            let name = if lang == "pl" && !e.pl.is_empty() {
                e.pl.clone()
            } else if !e.en.is_empty() {
                e.en.clone()
            } else {
                e.id.clone()
            };
            let primary_muscle_labels = e
                .primary
                .iter()
                .map(|m| localized_map_label(&catalog.muscles, m, &lang))
                .collect();
            let secondary_muscle_labels = e
                .secondary
                .iter()
                .map(|m| localized_map_label(&catalog.muscles, m, &lang))
                .collect();
            let equipment = e.equipment.clone().unwrap_or_default();
            let equipment_label = if equipment.is_empty() {
                String::new()
            } else {
                localized_map_label(&catalog.equipment, &equipment, &lang)
            };
            let category_label = localized_map_label(&catalog.categories, &e.category, &lang);
            let level_label = localized_map_label(&catalog.levels, &e.level, &lang);
            let instructions = if lang == "pl" {
                catalog
                    .instructions_pl
                    .get(&e.id)
                    .or_else(|| catalog.instructions_en.get(&e.id))
                    .cloned()
                    .unwrap_or_default()
            } else {
                catalog
                    .instructions_en
                    .get(&e.id)
                    .or_else(|| catalog.instructions_pl.get(&e.id))
                    .cloned()
                    .unwrap_or_default()
            };

            ExerciseItemDto {
                id: e.id.clone(),
                name,
                name_pl: e.pl.clone(),
                name_en: e.en.clone(),
                aliases: e.aliases.clone(),
                primary_muscles: e.primary.clone(),
                primary_muscle_labels,
                secondary_muscles: e.secondary.clone(),
                secondary_muscle_labels,
                equipment,
                equipment_label,
                category: e.category.clone(),
                category_label,
                level: e.level.clone(),
                level_label,
                instructions,
            }
        })
        .collect();

    let mut muscles: Vec<ExerciseMuscleGroupDto> = catalog
        .muscles
        .keys()
        .map(|id| ExerciseMuscleGroupDto {
            id: id.clone(),
            label: localized_map_label(&catalog.muscles, id, &lang),
            count: catalog.muscle_counts.get(id).copied().unwrap_or(0),
        })
        .collect();
    muscles.sort_by_key(|a| a.label.to_lowercase());

    ExerciseSearchResultDto {
        total,
        locale: lang,
        muscles,
        items,
    }
}

// ---------------------------------------------------------------------------
// Tauri AppBackend coordination helpers
// ---------------------------------------------------------------------------

struct BackendContextSnapshot {
    vault_root: Option<String>,
    locale: String,
    enabled_map: EnabledMap,
}

fn read_backend_context<R: Runtime>(
    app: &AppHandle<R>,
    requested_locale: Option<&str>,
) -> BackendContextSnapshot {
    let state = app.state::<Mutex<AppBackend>>();
    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
    let vault_root = backend.active_vault_path().map(str::to_owned);

    let locale = if let Some(loc) = requested_locale.map(str::trim).filter(|s| !s.is_empty()) {
        normalize_locale(Some(loc))
    } else {
        let detected = backend
            .dispatch("settings.get", JsonValue::Null)
            .ok()
            .and_then(|v| {
                v.get("language")
                    .and_then(JsonValue::as_str)
                    .map(str::to_owned)
            });
        normalize_locale(detected.as_deref())
    };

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

    BackendContextSnapshot {
        vault_root,
        locale,
        enabled_map,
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
    let app_for_refresh = app.clone();
    let root_for_refresh = vault_root;
    let events = tauri::async_runtime::spawn_blocking(move || {
        let state = app_for_refresh.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.on_external_change(&root_for_refresh);
        let mut drained = backend.drain_events();
        if !drained
            .iter()
            .any(|ev| matches!(ev, ShellEvent::VaultChanged { .. }))
        {
            drained.push(ShellEvent::VaultChanged {
                vault_path: root_for_refresh,
                reason: VaultChangeReason::Pages,
            });
        }
        drained
    })
    .await;

    match events {
        Ok(list) => {
            for ev in list {
                if let Err(e) = app.emit(SHELL_EVENT, ev) {
                    log::warn!("cannot emit {SHELL_EVENT} after Luau extension write: {e}");
                }
            }
        }
        Err(e) => {
            log::warn!("failed to refresh AppBackend after Luau extension write: {e}");
        }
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
    tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app, locale.as_deref());
        let runtime = app.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::List {
            vault_root: ctx.vault_root,
            locale: ctx.locale,
            enabled_map: ctx.enabled_map,
            reply: tx,
        })?;
        rx.recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())?
    })
    .await
    .map_err(|e| format!("ext_vm_list worker failed: {e}"))?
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
        let ctx = read_backend_context(&app, locale.as_deref());
        let vault_root = ctx
            .vault_root
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::RenderView {
            vault_root,
            locale: ctx.locale,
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
    let app_for_work = app.clone();
    let (vault_root, result) = tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None);
        let vault_root = ctx
            .vault_root
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app_for_work.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::DispatchAction {
            vault_root: vault_root.clone(),
            locale: ctx.locale,
            extension_id,
            view_id,
            action_id,
            payload,
            form_state,
            reply: tx,
        })?;
        let res = rx
            .recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())??;
        Ok::<_, String>((vault_root, res))
    })
    .await
    .map_err(|e| format!("ext_vm_dispatch_action worker failed: {e}"))??;

    refresh_backend_if_mutated(&app, vault_root, &result.mutated_paths).await;
    Ok(result)
}

/// Executes a named Luau extension command in the sandboxed VM and refreshes `AppBackend` when
/// vault notes are mutated.
#[tauri::command]
pub async fn ext_vm_run_command<R: Runtime>(
    app: AppHandle<R>,
    extension_id: String,
    command_id: String,
    args: Option<JsonValue>,
) -> Result<ExtCommandResultDto, String> {
    let app_for_work = app.clone();
    let (vault_root, result) = tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None);
        let vault_root = ctx
            .vault_root
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app_for_work.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::RunCommand {
            vault_root: vault_root.clone(),
            locale: ctx.locale,
            extension_id,
            command_id,
            args,
            reply: tx,
        })?;
        let res = rx
            .recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())??;
        Ok::<_, String>((vault_root, res))
    })
    .await
    .map_err(|e| format!("ext_vm_run_command worker failed: {e}"))??;

    refresh_backend_if_mutated(&app, vault_root, &result.mutated_paths).await;
    Ok(result)
}

/// Evaluates an ad-hoc Luau snippet synchronously on the VM worker thread (used by `ipc_server`).
impl ExtensionsVmRuntime {
    pub fn eval_console_blocking(
        &self,
        vault_root: Option<&str>,
        code: &str,
        extension_id: Option<&str>,
    ) -> ExtConsoleResultDto {
        let Some(root) = vault_root else {
            return ExtConsoleResultDto {
                ok: false,
                status: "error".to_owned(),
                output: String::new(),
                value: JsonValue::Null,
                logs: Vec::new(),
                elapsed_ms: 0,
                mutated_paths: Vec::new(),
                error: Some("No active vault is open.".to_owned()),
            };
        };
        let (tx, rx) = mpsc::channel();
        if let Err(e) = self.send(WorkerCommand::EvalConsole {
            vault_root: root.to_owned(),
            locale: "en".to_owned(),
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
            },
        }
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
    let (vault_root, result) = tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None);
        let vault_root = ctx
            .vault_root
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app_for_work.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::EvalConsole {
            vault_root: vault_root.clone(),
            locale: ctx.locale,
            code,
            extension_id,
            reply: tx,
        })?;
        let res = rx
            .recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())??;
        Ok::<_, String>((vault_root, res))
    })
    .await
    .map_err(|e| format!("ext_vm_eval_console worker failed: {e}"))??;

    refresh_backend_if_mutated(&app, vault_root, &result.mutated_paths).await;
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
        let ctx = read_backend_context(&app_for_work, None);
        let vault_root = ctx
            .vault_root
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app_for_work.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::EvalMacro {
            vault_root,
            locale: ctx.locale,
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
    let app_for_work = app.clone();
    let (vault_root, result) = tauri::async_runtime::spawn_blocking(move || {
        let ctx = read_backend_context(&app_for_work, None);
        let vault_root = ctx
            .vault_root
            .ok_or_else(|| "No active vault is open.".to_owned())?;
        let runtime = app_for_work.state::<ExtensionsVmRuntime>();
        let (tx, rx) = mpsc::channel();
        runtime.send(WorkerCommand::AnswerQuestion {
            vault_root: vault_root.clone(),
            locale: ctx.locale,
            call_id,
            is_wasm: is_wasm.unwrap_or(false),
            cancelled: cancelled.unwrap_or(false),
            answer,
            reply: tx,
        })?;
        let res = rx
            .recv()
            .map_err(|_| "Luau VM worker disconnected".to_owned())??;
        Ok::<_, String>((vault_root, res))
    })
    .await
    .map_err(|e| format!("ext_vm_answer_question worker failed: {e}"))??;

    refresh_backend_if_mutated(&app, vault_root, &result.mutated_paths).await;
    Ok(result)
}

/// Searches the offline bundled Gym Log exercise catalog (`exercises.json` + localized PL/EN
/// instructions).
#[tauri::command]
pub async fn ext_vm_exercises_search(
    query: Option<String>,
    muscle_group: Option<String>,
    locale: Option<String>,
    limit: Option<usize>,
) -> Result<ExerciseSearchResultDto, String> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        search_exercises(
            query.as_deref(),
            muscle_group.as_deref(),
            locale.as_deref(),
            limit,
        )
    })
    .await
    .map_err(|e| format!("ext_vm_exercises_search worker failed: {e}"))?;
    Ok(result)
}

// ---------------------------------------------------------------------------
// Unit & Integration Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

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

        let mut session =
            VmSession::open(&dir.path().to_string_lossy(), "pl").expect("open VM session");
        let list = session.list_dto(&HashMap::new());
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

        let custom = list
            .extensions
            .iter()
            .find(|e| e.id == "custom-hello")
            .expect("vault extension page loaded");
        assert!(!custom.builtin);
        assert!(custom.errors.is_empty(), "{:?}", custom.errors);
        let rendered = session.render_view("custom-hello", Some("hello"), None);
        assert!(rendered.error.is_none(), "{:?}", rendered.error);
        assert_eq!(rendered.title, "Hello Custom");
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

    #[test]
    fn special_folder_wasm_plugin_note_loads_renders_and_runs_in_tauri_vm() {
        let dir = tempdir().expect("temp vault");
        fs::write(dir.path().join("Alpha.md"), "# Alpha\nHello\n").expect("write note");

        let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
        let wasm_bytes = fs::read(&wasm_path).expect("example_hello.wasm fixture");
        let note_md = brulion_wasm_plugins::pack_wasm_plugin_note(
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
        .expect("pack wasm plugin note");

        fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
        fs::write(dir.path().join("Plugins/Hello.md"), note_md).expect("write wasm note");

        let mut session =
            VmSession::open(&dir.path().to_string_lossy(), "en").expect("open VM session");
        let list = session.list_dto(&HashMap::new());
        assert!(list.vm_version.contains("wasmi"));

        let hello_ext = list
            .extensions
            .iter()
            .find(|e| e.id == "hello")
            .expect("special-folder WASM plugin `hello` should be listed");
        assert!(!hello_ext.builtin);
        assert!(hello_ext.errors.is_empty(), "{:?}", hello_ext.errors);
        assert!(hello_ext.commands.iter().any(|c| c.id == "hello"));
        assert!(hello_ext.views.iter().any(|v| v.id == "summary"));

        let cmd = session.run_command("hello", "hello", None);
        assert!(cmd.ok, "{:?}", cmd.error);
        assert!(
            cmd.output.contains("Hello from WASM!"),
            "unexpected output: {}",
            cmd.output
        );

        let view = session.render_view("hello", Some("summary"), None);
        assert!(view.error.is_none(), "{:?}", view.error);
        let inc_payload = find_button_by_action(&view.root, "increment")
            .expect("summary view should have increment button")
            .clone();
        let act = session.dispatch_action(
            "hello",
            Some("summary"),
            "increment",
            Some(&inc_payload),
            None,
        );
        assert!(act.ok, "{:?}", act.error);
    }
}
