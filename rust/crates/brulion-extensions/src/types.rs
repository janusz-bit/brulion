//! Pure-Rust extension metadata, result, resource, and hook types shared by
//! `brulion-extensions`, `brulion-wasm-plugins`, `brulion-app-shell`, `brulion-cli`, and
//! `src-tauri`.

use std::collections::{BTreeMap, HashSet};

use crate::appapi::ThemeLayer;
use crate::host::Variant;

/// Hook event names supported by Brulion's plugin reactions (`docs/EXTENSIONS.md` "Hooks").
pub const HOOK_EVENTS: &[&str] = &[
    "save", "change", "task", "journal", "open", "day", "timer", "route",
];

/// Returns the supported hook event names.
pub fn hook_events() -> Vec<&'static str> {
    HOOK_EVENTS.to_vec()
}

/// The limits of every plugin call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Per call, resume and load.
    pub timeout_ms: i64,
    /// The VM's heap; `<= 0`: no limit.
    pub memory_bytes: i64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            timeout_ms: 2000,
            memory_bytes: 64 << 20,
        }
    }
}

/// A value of [`Extension::data`]: a value, or a file (a resource) read when `brulion.data()`
/// first asks for it — a ".json" file parsed, any other as its text.
#[derive(Debug, Clone, PartialEq)]
pub enum DataValue {
    Value(Variant),
    File(String),
    /// A file built into the program (a built-in plugin's resource): read as `File` is, from
    /// its text; `name` ends in ".json" for a parsed one.
    Embedded {
        name: &'static str,
        text: &'static str,
    },
    /// Same as [`DataValue::Embedded`], stored raw-DEFLATE compressed in `.rodata` and inflated
    /// only when first read so embedded catalogs do not bloat binaries or keep unused RAM.
    EmbeddedCompressed {
        name: &'static str,
        deflate: &'static [u8],
    },
}

impl DataValue {
    /// Returns the UTF-8 text of an embedded resource (decompressing on demand if compressed).
    pub fn embedded_text(&self) -> Option<std::borrow::Cow<'static, str>> {
        match self {
            DataValue::Embedded { text, .. } => Some(std::borrow::Cow::Borrowed(text)),
            DataValue::EmbeddedCompressed { deflate, .. } => {
                let bytes = inflate_deflate(deflate);
                Some(std::borrow::Cow::Owned(
                    String::from_utf8(bytes).expect("embedded extension resource is valid UTF-8"),
                ))
            }
            DataValue::Value(_) | DataValue::File(_) => None,
        }
    }
}

/// Decompresses a raw DEFLATE blob embedded by `build.rs`.
pub(crate) fn inflate_deflate(compressed: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut decoder = flate2::read::DeflateDecoder::new(compressed);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .expect("embedded DEFLATE asset decompression failed");
    out
}

/// Extension descriptor holding metadata, permissions, and bundled read-only data.
#[derive(Debug, Clone, Default)]
pub struct Extension {
    /// "silownia".
    pub id: String,
    /// Optional source text (kept for metadata/tests; Luau execution has been removed).
    pub source: String,
    /// "write" lets it change notes (reading is always allowed).
    pub permissions: Vec<String>,
    /// `brulion.data(name)`: read-only data bundled with it (parsed JSON, or a file).
    pub data: BTreeMap<String, DataValue>,
    /// The name in error messages ("Licznik słów:14: …"); "" = the id.
    pub name: String,
    /// Or, instead of `source`, the file that holds it (UTF-8), read when loaded.
    pub source_file: String,
    /// Or an embedded static source text (always `None` for WASM-only built-ins).
    pub embedded_source: Option<&'static str>,
}

impl Extension {
    /// An extension with its id and source, no permissions and no data.
    pub fn new(id: impl Into<String>, source: impl Into<String>) -> Self {
        Extension {
            id: id.into(),
            source: source.into(),
            ..Extension::default()
        }
    }

    /// With these permissions.
    #[must_use]
    pub fn permissions<S: Into<String>>(
        mut self,
        permissions: impl IntoIterator<Item = S>,
    ) -> Self {
        self.permissions = permissions.into_iter().map(Into::into).collect();
        self
    }

    /// With this name in error messages.
    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
}

/// What `extension` holds as UTF-8 bytes: its `source`, or its `source_file` read now.
pub fn source_bytes(extension: &Extension) -> Vec<u8> {
    if let Some(text) = extension.embedded_source {
        return text.as_bytes().to_vec();
    }
    if extension.source_file.is_empty() {
        extension.source.clone().into_bytes()
    } else {
        std::fs::read(&extension.source_file).unwrap_or_default()
    }
}

/// What `extension` holds as text.
pub fn source_text(extension: &Extension) -> String {
    if let Some(text) = extension.embedded_source {
        return text.to_string();
    }
    if extension.source_file.is_empty() {
        extension.source.clone()
    } else {
        String::from_utf8_lossy(&source_bytes(extension)).into_owned()
    }
}

/// `stored` itself, or what its file holds (read and parsed now; nothing is kept).
pub fn resolved_data(stored: &DataValue) -> Variant {
    match stored {
        DataValue::Value(v) => v.clone(),
        DataValue::File(path) => {
            let Ok(bytes) = std::fs::read(path) else {
                return Variant::Null;
            };
            data_from_bytes(path, &bytes)
        }
        DataValue::Embedded { name, text } => data_from_bytes(name, text.as_bytes()),
        DataValue::EmbeddedCompressed { name, deflate } => {
            let bytes = inflate_deflate(deflate);
            data_from_bytes(name, &bytes)
        }
    }
}

/// What a data file holds: a ".json" file parsed, any other as its text.
fn data_from_bytes(name: &str, bytes: &[u8]) -> Variant {
    if name.to_ascii_lowercase().ends_with(".json") {
        match brulion_qtjson::parse(bytes) {
            Ok(json) => json_to_variant(&json),
            Err(_) => Variant::Null,
        }
    } else {
        Variant::String(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// `QJsonValue::toVariant()`.
pub(crate) fn json_to_variant(value: &brulion_qtjson::Value) -> Variant {
    use brulion_qtjson::Value as J;
    match value {
        J::Null | J::Undefined => Variant::Null,
        J::Bool(b) => Variant::Bool(*b),
        J::Integer(i) => Variant::Int(*i),
        J::Double(d) => Variant::Double(*d),
        J::String(s) => Variant::String(s.as_str().to_string()),
        J::Array(items) => Variant::List(items.iter().map(json_to_variant).collect()),
        J::Object(object) => Variant::Map(
            object
                .iter()
                .map(|(k, v)| (k.as_str().to_string(), json_to_variant(v)))
                .collect(),
        ),
    }
}

/// How a call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// A plugin error: `error` has the message.
    Error,
    /// Waiting for an answer: `value` is the question, continue with `resume`.
    Suspended,
    Timeout,
    OutOfMemory,
    StackOverflow,
    /// No such plugin, command, view or action.
    NotFound,
}

impl Status {
    /// The name the sandbox's report and tests give a status.
    pub fn name(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Error => "error",
            Status::Suspended => "waiting",
            Status::Timeout => "timeout",
            Status::OutOfMemory => "out_of_memory",
            Status::StackOverflow => "stack_overflow",
            Status::NotFound => "not_found",
        }
    }
}

/// What a plugin call returned.
#[derive(Debug, Clone, PartialEq)]
pub struct CallResult {
    pub status: Status,
    /// A text, a number, a bool, a list, a map or null.
    pub value: Variant,
    pub error: String,
    /// The call's id once it waited (Suspended: resume it with this; a later result of it: its
    /// end), 0 for a call that never waited.
    pub call: i64,
}

impl CallResult {
    pub fn ok(&self) -> bool {
        self.status == Status::Ok
    }

    pub fn failed(status: Status, error: impl Into<String>) -> Self {
        CallResult {
            status,
            value: Variant::Null,
            error: error.into(),
            call: 0,
        }
    }
}

/// A command a plugin registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandInfo {
    pub extension: String,
    /// The stable id within the plugin ("start").
    pub name: String,
    /// The palette's label (`meta.label`), else the name.
    pub label: String,
    /// `meta.block`: it works on the block under the caret (`ctx.block`).
    pub needs_block: bool,
    /// `meta.palette ~= false`: the palette offers it (else only the app or a view runs it).
    pub palette: bool,
    /// `meta.key`: the keyboard shortcut it suggests ("Ctrl+Alt+W"), "" = none.
    pub key: String,
    /// `meta.chat`: a chat partner — the AI chat may let it answer a conversation
    /// (`ctx.messages`); the palette does not offer it unless `meta.palette` says so.
    pub chat: bool,
}

impl CommandInfo {
    /// Whether a list of commands (the palette, the Extensions page) offers it: not one its
    /// plugin keeps for its own views and callers (`palette = false`), and not one that works
    /// on the block under the caret (`block = true`).
    pub fn is_offered(&self) -> bool {
        self.palette && !self.needs_block
    }
}

/// A view a plugin registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewInfo {
    pub extension: String,
    pub name: String,
    pub actions: Vec<String>,
    /// `meta.label`: a view the palette offers; "" = none.
    pub label: String,
    /// `meta.icon`, an icon name of the app ("" = the extensions' own).
    pub icon: String,
    /// `meta.panel`: a section of the side panel beside "page"s, "journal" days or "all" of them,
    /// or of the pages panel ("sidebar"); "" = none.
    pub panel: String,
}

/// A macro a plugin offers: `{{ext:<plugin>/<name> …}}` in a note shows what it returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroInfo {
    pub extension: String,
    pub name: String,
    /// `meta.description`: what it shows (the editor's suggestions).
    pub description: String,
    /// `meta.args`: its arguments' names, for the suggestions.
    pub arguments: Vec<String>,
    /// `meta.example`: arguments to suggest.
    pub example: String,
}

/// A variable a plugin offers to templates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableInfo {
    pub extension: String,
    pub name: String,
    pub description: String,
    pub arguments: Vec<String>,
}

/// What calls read of the notebook while a recording is on: a macro is computed again when one
/// of these changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reads {
    /// The notes it read by name.
    pub paths: HashSet<String>,
    /// Names it read that are no note, folded.
    pub names: HashSet<String>,
    /// A query, a search, a list of pages or blocks, the revision: any note.
    pub everything: bool,
}

/// A hook registration a plugin declared (docs/EXTENSIONS.md "Hooks").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookInfo {
    /// In the order of registration.
    pub id: i64,
    pub extension: String,
    /// One of [`HOOK_EVENTS`].
    pub event: String,
}

/// One plugin's overrides of the theme, in the order the plugins set them.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeInfo {
    pub extension: String,
    pub layer: ThemeLayer,
}
