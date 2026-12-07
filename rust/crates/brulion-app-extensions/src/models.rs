//! UI-free list models for extensions (`extensionmodels.{h,cpp}`, `ExtensionFormModel` from
//! `workspaceextensions.cpp`):
//!
//! * [`ExtensionListModel`] — the extensions shown in Settings -> Extensions (built-ins, pages,
//!   overrides, and live code).
//! * [`ExtensionConsoleModel`] — the Luau console's log/input/result/error lines and input history.
//! * [`ExtensionFormModel`] — fields of an active `brulion.form` dialog.

use brulion_extensions::text::left;
use brulion_extensions::viewtree::{format_number, parse_number, step_number};
use brulion_extensions::{Variant, VariantExt, VariantMap, vtext};

use crate::events::{ModelEvent, Roles};

// ---- ExtensionListModel -------------------------------------------------------------------------

/// One row of [`ExtensionListModel`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtensionRow {
    pub id: String,
    pub title: String,
    /// `"builtin"` | `"page"` | `"override"` | `"live"`.
    pub kind: String,
    /// `"running"` | `"off"` | `"pending"` | `"error"` | `"disabled"`.
    pub state: String,
    /// First line of error or status message.
    pub message: String,
    pub path: String,
    pub permissions: Vec<String>,
    pub description: String,
    pub commands: usize,
    pub views: usize,
    pub hooks: usize,
    /// 0-based page line of the error (`None` when unknown).
    pub error_line: Option<usize>,
    /// Number of declared settings (`brulion.settings`).
    pub settings: usize,
    /// Extension pages required via `brulion.require`.
    pub modules: Vec<String>,
    /// Number of Luau type-checker warnings (`typecheck`).
    pub types: usize,
    /// Summary of type-check problems.
    pub type_message: String,
}

/// Role names matching `ExtensionListModel::roleNames()`.
pub const EXTENSION_LIST_ROLES: &[&str] = &[
    "extId",
    "extTitle",
    "extKind",
    "extState",
    "extMessage",
    "extPath",
    "extPermissions",
    "extDescription",
    "extCommands",
    "extViews",
    "extHooks",
    "extErrorLine",
    "extSettings",
    "extModules",
    "extTypes",
    "extTypeMessage",
];

/// List model for Settings -> Extensions (`ExtensionListModel`).
#[derive(Debug, Default)]
pub struct ExtensionListModel {
    rows: Vec<ExtensionRow>,
    events: Vec<ModelEvent>,
}

impl ExtensionListModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn role_names() -> &'static [&'static str] {
        EXTENSION_LIST_ROLES
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn rows(&self) -> &[ExtensionRow] {
        &self.rows
    }

    pub fn get(&self, row: usize) -> Option<&ExtensionRow> {
        self.rows.get(row)
    }

    /// Replace rows: if the row count is unchanged, emits `Changed` in place so delegates keep
    /// focus; otherwise emits `Reset` + `CountChanged`.
    pub fn set_rows(&mut self, rows: Vec<ExtensionRow>) {
        if rows == self.rows {
            return;
        }
        let count_changes = rows.len() != self.rows.len();
        if count_changes {
            self.rows = rows;
            self.events.push(ModelEvent::Reset);
            self.events.push(ModelEvent::CountChanged);
            return;
        }
        self.rows = rows;
        if !self.rows.is_empty() {
            self.events.push(ModelEvent::Changed {
                first: 0,
                last: self.rows.len() - 1,
                roles: Roles::All,
            });
        }
    }

    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        std::mem::take(&mut self.events)
    }
}

// ---- ExtensionConsoleModel ----------------------------------------------------------------------

/// One line in [`ExtensionConsoleModel`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsoleLine {
    /// `"input"` | `"result"` | `"log"` | `"error"` | `"info"`.
    pub kind: String,
    pub text: String,
    pub source: String,
    /// Monotonically increasing sequence number (never resets on `clear`).
    pub number: i64,
}

/// Role names matching `ExtensionConsoleModel::roleNames()`.
pub const CONSOLE_ROLES: &[&str] = &["lineKind", "lineText", "lineSource"];

/// Log and REPL history model (`ExtensionConsoleModel`).
#[derive(Debug)]
pub struct ExtensionConsoleModel {
    lines: Vec<ConsoleLine>,
    inputs: Vec<String>,
    next_number: i64,
    events: Vec<ModelEvent>,
    appended: Vec<ConsoleLine>,
}

impl Default for ExtensionConsoleModel {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            inputs: Vec::new(),
            next_number: 1,
            events: Vec::new(),
            appended: Vec::new(),
        }
    }
}

impl ExtensionConsoleModel {
    pub const MAX_LINES: usize = 1000;
    const MAX_LINE_CHARS: usize = 20_000;
    const MAX_INPUTS: usize = 200;

    pub fn new() -> Self {
        Self::default()
    }

    /// Number of the newest line (`0` before the first line).
    pub fn last_number(&self) -> i64 {
        self.next_number - 1
    }

    /// Number of the oldest kept line (`last_number() + 1` when empty).
    pub fn first_number(&self) -> i64 {
        self.lines.first().map_or(self.next_number, |l| l.number)
    }

    pub fn role_names() -> &'static [&'static str] {
        CONSOLE_ROLES
    }

    pub fn row_count(&self) -> usize {
        self.lines.len()
    }

    pub fn lines(&self) -> &[ConsoleLine] {
        &self.lines
    }

    pub fn get(&self, row: usize) -> Option<&ConsoleLine> {
        self.lines.get(row)
    }

    pub fn input_count(&self) -> usize {
        self.inputs.len()
    }

    pub fn append(
        &mut self,
        kind: impl Into<String>,
        text: impl Into<String>,
        source: impl Into<String>,
    ) {
        let kind = kind.into();
        let text = text.into();
        let source = source.into();

        if self.lines.len() >= Self::MAX_LINES {
            let drop = Self::MAX_LINES / 10;
            self.lines.drain(0..drop);
            self.events.push(ModelEvent::Removed {
                first: 0,
                last: drop - 1,
            });
        }
        let number = self.next_number;
        self.next_number += 1;
        let clipped = left(&text, Self::MAX_LINE_CHARS).to_string();
        let row = self.lines.len();
        let line = ConsoleLine {
            kind: kind.clone(),
            text: clipped,
            source,
            number,
        };
        self.lines.push(line.clone());
        self.events.push(ModelEvent::Inserted {
            first: row,
            last: row,
        });
        if kind == "input" && self.inputs.last().map(String::as_str) != Some(text.as_str()) {
            self.inputs.push(text);
            if self.inputs.len() > Self::MAX_INPUTS {
                self.inputs.remove(0);
            }
        }
        self.events.push(ModelEvent::CountChanged);
        self.appended.push(line);
    }

    /// Lines after sequence number `since` (`since < 0` returns the last `limit` lines), up to
    /// `limit` items, formatted as `[{n, kind, text, source}]`.
    pub fn lines_after(&self, since: i64, limit: usize) -> Vec<Variant> {
        if limit == 0 || self.lines.is_empty() {
            return Vec::new();
        }
        let from = if since < 0 {
            self.lines.len().saturating_sub(limit)
        } else {
            let first = self.lines[0].number;
            let offset = since.saturating_add(1).saturating_sub(first);
            if offset <= 0 {
                0
            } else {
                (offset as usize).min(self.lines.len())
            }
        };
        self.lines[from..]
            .iter()
            .take(limit)
            .map(|l| {
                let mut map = VariantMap::new();
                map.insert("n".into(), Variant::Int(l.number));
                map.insert("kind".into(), vtext(&l.kind));
                map.insert("text".into(), vtext(&l.text));
                map.insert("source".into(), vtext(&l.source));
                Variant::Map(map)
            })
            .collect()
    }

    pub fn clear(&mut self) {
        if self.lines.is_empty() {
            return;
        }
        self.lines.clear();
        self.events.push(ModelEvent::Reset);
        self.events.push(ModelEvent::CountChanged);
    }

    /// `back = 0` is the most recent input, `1` is the previous one, etc.
    pub fn input_at(&self, back: usize) -> String {
        if back < self.inputs.len() {
            self.inputs[self.inputs.len() - 1 - back].clone()
        } else {
            String::new()
        }
    }

    /// Whole console rendered as plain text (for copying).
    pub fn text(&self) -> String {
        let mut out = Vec::with_capacity(self.lines.len());
        for l in &self.lines {
            if l.kind == "input" {
                out.push(format!("> {}", l.text.replace('\n', "\n  ")));
            } else if !l.source.is_empty() && l.kind != "result" {
                out.push(format!("{}: {}", l.source, l.text));
            } else {
                out.push(l.text.clone());
            }
        }
        out.join("\n")
    }

    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        std::mem::take(&mut self.events)
    }

    /// Drain lines appended since the last call (the C++ `lineAppended` signal).
    pub fn take_appended(&mut self) -> Vec<ConsoleLine> {
        std::mem::take(&mut self.appended)
    }
}

// ---- ExtensionFormModel -------------------------------------------------------------------------

/// One field of [`ExtensionFormModel`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FormField {
    pub key: String,
    pub label: String,
    /// `"number"` | `"text"`.
    pub kind: String,
    pub value: f64,
    pub step: f64,
    pub unit: String,
    pub text: String,
    pub placeholder: String,
}

/// Role names matching `ExtensionFormModel::roleNames()`.
pub const FORM_ROLES: &[&str] = &[
    "fieldKey",
    "fieldLabel",
    "fieldKind",
    "fieldValue",
    "fieldStep",
    "fieldUnit",
    "fieldText",
    "fieldDisplay",
    "fieldPlaceholder",
];

const ROLE_VALUE: usize = 3;
const ROLE_TEXT: usize = 6;
const ROLE_DISPLAY: usize = 7;

/// Model of an active `brulion.form` question (`ExtensionFormModel`).
#[derive(Debug)]
pub struct ExtensionFormModel {
    fields: Vec<FormField>,
    comma: bool,
    events: Vec<ModelEvent>,
}

impl Default for ExtensionFormModel {
    fn default() -> Self {
        Self {
            fields: Vec::new(),
            comma: true,
            events: Vec::new(),
        }
    }
}

impl ExtensionFormModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn role_names() -> &'static [&'static str] {
        FORM_ROLES
    }

    pub fn row_count(&self) -> usize {
        self.fields.len()
    }

    pub fn fields(&self) -> &[FormField] {
        &self.fields
    }

    pub fn get(&self, row: usize) -> Option<&FormField> {
        self.fields.get(row)
    }

    pub fn display_at(&self, row: usize) -> String {
        self.fields
            .get(row)
            .map(|f| format_number(f.value, self.comma))
            .unwrap_or_default()
    }

    pub fn set_comma(&mut self, comma: bool) {
        self.comma = comma;
    }

    pub fn comma(&self) -> bool {
        self.comma
    }

    pub fn reset(&mut self, fields: &[Variant]) {
        self.fields.clear();
        for v in fields {
            let map = v.to_map();
            let key = map.get("key").map(Variant::to_qstring).unwrap_or_default();
            if key.is_empty() {
                continue;
            }
            let label = map
                .get("label")
                .map(Variant::to_qstring)
                .unwrap_or_default();
            let kind = map
                .get("kind")
                .map(Variant::to_qstring)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "number".to_string());
            let unit = map.get("unit").map(Variant::to_qstring).unwrap_or_default();
            let value = map.get("value").map(VariantExt::to_f64).unwrap_or(0.0);
            let mut step = map.get("step").map(VariantExt::to_f64).unwrap_or(1.0);
            if !step.is_finite() || step <= 0.0 {
                step = 1.0;
            }
            let text = if kind == "number" {
                String::new()
            } else {
                map.get("value")
                    .map(Variant::to_qstring)
                    .unwrap_or_default()
            };
            let placeholder = map
                .get("placeholder")
                .map(Variant::to_qstring)
                .unwrap_or_default();
            self.fields.push(FormField {
                key,
                label,
                kind,
                value,
                step,
                unit,
                text,
                placeholder,
            });
        }
        self.events.push(ModelEvent::Reset);
    }

    pub fn values(&self) -> VariantMap {
        let mut out = VariantMap::new();
        for f in &self.fields {
            if f.kind == "number" {
                out.insert(f.key.clone(), Variant::Double(f.value));
            } else {
                out.insert(f.key.clone(), Variant::String(f.text.clone()));
            }
        }
        out
    }

    pub fn set_number(&mut self, row: usize, value: f64) {
        if row >= self.fields.len() || !value.is_finite() {
            return;
        }
        self.fields[row].value = value.max(0.0);
        self.events.push(ModelEvent::Changed {
            first: row,
            last: row,
            roles: Roles::Some(vec![ROLE_VALUE, ROLE_DISPLAY]),
        });
    }

    pub fn set_text(&mut self, row: usize, text: impl Into<String>) {
        if row >= self.fields.len() {
            return;
        }
        self.fields[row].text = text.into();
        self.events.push(ModelEvent::Changed {
            first: row,
            last: row,
            roles: Roles::Some(vec![ROLE_TEXT]),
        });
    }

    pub fn set_number_text(&mut self, row: usize, text: &str) {
        let Some(unit) = self.fields.get(row).map(|f| f.unit.clone()) else {
            return;
        };
        if let Some(value) = parse_number(text, &unit) {
            self.set_number(row, value);
        }
    }

    pub fn first_text_field(&self) -> Option<usize> {
        self.fields.iter().position(|f| f.kind == "text")
    }

    pub fn step(&mut self, row: usize, direction: i32) {
        let Some(f) = self.fields.get(row) else {
            return;
        };
        let next = step_number(f.value, f.step, direction);
        self.set_number(row, next);
    }

    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        std::mem::take(&mut self.events)
    }
}
