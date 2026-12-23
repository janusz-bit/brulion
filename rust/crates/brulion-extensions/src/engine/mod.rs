//! The Luau engine of Brulion's extensions (`engine.h`, docs/EXTENSIONS.md): one VM, every
//! extension in an environment of its own with its own read-only `brulion` table, compiled from
//! source by the host (scripts never see a compiler or a bytecode loader), every call in a thread
//! of its own.
//!
//! ```ignore
//! let engine = Engine::new();
//! engine.start(host, Limits::default())?;
//! engine.load(&Extension::new("silownia", source).permissions(["write"]));
//! let mut r = engine.run_command("silownia", "start", &ctx);
//! while r.status == Status::Suspended {
//!     // brulion.ask / brulion.choose / brulion.form: r.value = the question
//!     r = engine.resume(answer);          // Variant::Null = cancelled (choose and form give nil)
//! }
//! engine.render("silownia", "today", &params)          // a view: r.value = its node tree
//! engine.act("silownia", "today", "addSet", &args)     // one of the view's actions
//! engine.evaluate("*console*", "1 + 1", "console")     // the console: r.value = 2
//! ```
//!
//! Limits ([`Limits`]): a time limit per call (also per resume and load) enforced by the VM's
//! interrupt callback — safepoints at loops, calls, returns and the pattern matcher; the plain
//! string search is replaced by a linear one — and a memory limit through mlua's allocator.
//! Neither can be caught by the script: past the deadline the call's thread is yielded (a yield
//! never unwinds through `pcall`) and an error is raised wherever a yield is impossible, at every
//! following safepoint. A memory error a script catches with `pcall` is noticed by `pcall`'s
//! wrapper and ends the call at the next safepoint. Errors name the extension and the line.
//!
//! Waiting calls ([`Status::Suspended`], `value` = the question, [`CallResult::call`] its id): a
//! call that asks the host for something suspends until [`Engine::resume_call`]; other calls run
//! meanwhile.
//!
//! * `{kind: "ask", prompt}` → resume with a text
//! * `{kind: "choose", prompt, options: [string]}` → a text or null (nil)
//! * `{kind: "form", title, fields: [{key, label, kind, value, step, unit, options}]}` → a map or null
//! * `{kind: "ai", request: {prompt | messages, system, model, maxTokens, effort}}` → `{text, model, …}` or `{error}`
//!
//! One call executes at a time; any number may wait. Loading an extension again drops its waiting
//! calls. Not thread-safe: one engine is used from one thread (the VM is `!Send`).

mod api;
mod app;
mod env;
mod settings;

pub use app::ThemeInfo;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::c_void;
use std::rc::Rc;
use std::time::Instant;

use mlua::thread::ThreadStatus;
use mlua::{Function, Lua, MultiValue, Table, Thread, Value};

use crate::appapi::{Contribution, InputRule, TagStyle, ViewReplacement};
use crate::convert::{push_variant, to_variant};
use crate::host::{Host, Variant, VariantExt, VariantMap, vmap, vtext};

const TIMEOUT: &str = "timeout: the extension ran too long";
const NO_MEMORY: &str = "not enough memory";
const BUSY: &str =
    "the extension engine is busy: a call runs (a host function may not start another)";
const NOT_STARTED: &str = "the extension engine is not started";

/// The limits of every call.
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
/// first asks for it — a ".json" file parsed, any other as its text — and kept by the engine until
/// [`Engine::drop_data`]. A catalog nobody opens then costs nothing.
#[derive(Debug, Clone, PartialEq)]
pub enum DataValue {
    Value(Variant),
    File(String),
    /// A file built into the program (a built-in extension's resource): read as `File` is, from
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

/// An extension to load.
#[derive(Debug, Clone, Default)]
pub struct Extension {
    /// "silownia".
    pub id: String,
    /// Luau source.
    pub source: String,
    /// "write" lets it change notes (reading is always allowed).
    pub permissions: Vec<String>,
    /// `brulion.data(name)`: read-only data bundled with it (parsed JSON, or a file).
    pub data: BTreeMap<String, DataValue>,
    /// The name in error messages ("Licznik słów:14: …"); "" = the id.
    pub name: String,
    /// Or, instead of `source`, the file that holds it (UTF-8), read when it is loaded and let
    /// go ("": `source`).
    pub source_file: String,
    /// Or the source built into the program (a built-in extension's): no copy of it is kept.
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

/// What `extension` runs as UTF-8 bytes: its `source`, or its `source_file` read now.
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

/// What `extension` runs as text (its page, a type check).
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
    /// A script error: `error` has the message (extension:line: …, a traceback).
    Error,
    /// Waiting for an answer: `value` is the question, continue with `resume`.
    Suspended,
    Timeout,
    OutOfMemory,
    StackOverflow,
    /// No such extension, command, view or action.
    NotFound,
}

impl Status {
    /// The name the sandbox's report and the self test give a status.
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

/// What a call gave (`Result` of the C++).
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

    fn failed(status: Status, error: impl Into<String>) -> Self {
        CallResult {
            status,
            value: Variant::Null,
            error: error.into(),
            call: 0,
        }
    }
}

/// A command an extension registered (`brulion.command`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandInfo {
    pub extension: String,
    /// The stable id within the extension ("start").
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
    /// extension keeps for its own views and callers (`palette = false`), and not one that works
    /// on the block under the caret (`block = true`), which such a list has none of to give it.
    pub fn is_offered(&self) -> bool {
        self.palette && !self.needs_block
    }
}

/// A view an extension registered (`brulion.view`).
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

/// A macro an extension offers (`brulion.macro`): `{{ext:<extension>/<name> …}}` in a note shows
/// what it returns.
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

/// A variable an extension offers to templates (`brulion.variable`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableInfo {
    pub extension: String,
    pub name: String,
    pub description: String,
    pub arguments: Vec<String>,
}

/// What calls read of the notebook while a recording is on ([`Engine::start_recording`]): a macro
/// is computed again when one of these changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reads {
    /// The notes it read by name.
    pub paths: HashSet<String>,
    /// Names it read that are no note, folded.
    pub names: HashSet<String>,
    /// A query, a search, a list of pages or blocks, the revision: any note.
    pub everything: bool,
}

/// A function an extension registered with `brulion.on(event, fn)` (docs/EXTENSIONS.md "Hooks").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookInfo {
    /// In the order of registration.
    pub id: i64,
    pub extension: String,
    /// One of [`Engine::hook_events`].
    pub event: String,
}

/// The timing the VM's interrupt consults (shared with its closure).
pub(crate) struct Timing {
    start: Instant,
    deadline_ns: Cell<u128>,
    ticks: Cell<u32>,
    timed_out: Cell<bool>,
    out_of_memory: Cell<bool>,
    yield_tried: Cell<bool>,
    /// The thread the host resumed (its address), null when none.
    running: Cell<*const c_void>,
}

impl Timing {
    fn new() -> Self {
        Timing {
            start: Instant::now(),
            deadline_ns: Cell::new(u128::MAX),
            ticks: Cell::new(0),
            timed_out: Cell::new(false),
            out_of_memory: Cell::new(false),
            yield_tried: Cell::new(false),
            running: Cell::new(std::ptr::null()),
        }
    }

    fn elapsed_ns(&self) -> u128 {
        self.start.elapsed().as_nanos()
    }
}

/// A command or a view.
pub(crate) struct Handler {
    pub extension: String,
    pub func: Function,
    pub actions: Option<Table>,
    pub label: String,
    pub needs_block: bool,
    pub icon: String,
    pub palette: bool,
    pub panel: String,
    pub key: String,
    pub chat: bool,
}

pub(crate) struct MacroEntry {
    pub extension: String,
    pub func: Function,
    pub description: String,
    pub arguments: Vec<String>,
    pub example: String,
}

pub(crate) struct Hook {
    pub extension: String,
    pub event: String,
    pub func: Function,
}

pub(crate) struct Loaded {
    pub env: Table,
    pub permissions: Vec<String>,
    pub data: BTreeMap<String, DataValue>,
    /// As errors name it: `Extension::name`, else the id.
    pub name: String,
    /// Declared with `brulion.settings` ([`Engine::settings_of`]).
    pub settings: Vec<Variant>,
    /// The pages `brulion.require` loaded, by path, in order.
    pub modules: Vec<String>,
    /// Path → the module's value.
    pub module_values: HashMap<String, Value>,
    /// The modules whose code runs now (a cycle is an error).
    pub requiring: Vec<String>,
}

pub(crate) struct Waiting {
    pub thread: Thread,
    pub extension: String,
    pub kind: String,
}

pub(crate) struct Running {
    pub extension: String,
    /// Its id when it waited before, else 0.
    pub call: i64,
}

#[derive(Default)]
pub(crate) struct State {
    pub loaded: HashMap<String, Loaded>,
    pub data_files: HashMap<String, Variant>,
    pub commands: HashMap<String, Handler>,
    pub views: HashMap<String, Handler>,
    pub hooks: BTreeMap<i64, Hook>,
    pub next_hook: i64,
    pub running: Option<Running>,
    /// The kind of the question the running call asked (None: it asked none).
    pub asking: Option<String>,
    pub waiting: BTreeMap<i64, Waiting>,
    pub next_call: i64,
    pub macros: HashMap<String, MacroEntry>,
    pub variables: HashMap<String, MacroEntry>,
    pub reads: Option<Reads>,
    /// A macro's or a variable's call runs: writes are refused.
    pub no_writes: bool,
    /// `load()`: what the top level returns is no result (a library's table).
    pub loading: bool,
    /// What the extensions declared for the app (`brulion.app`).
    pub app: app::AppState,
}

/// Everything the VM's callbacks reach.
pub(crate) struct Shared {
    pub lua: Lua,
    pub host: Rc<RefCell<dyn Host>>,
    pub st: RefCell<State>,
    pub timing: Rc<Timing>,
    pub limits: Cell<Limits>,
    pub ui: Table,
    pub prelude: env::Prelude,
}

/// The Luau engine; see the module's documentation.
pub struct Engine {
    shared: RefCell<Option<Rc<Shared>>>,
    limits: Cell<Limits>,
    /// What the app revisions of the VMs stopped so far came to: the counter goes on over a
    /// restart, and a stop that drops app state counts as a change.
    app_revision_base: Cell<i64>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("started", &self.is_started())
            .field("limits", &self.limits.get())
            .finish()
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        Engine {
            shared: RefCell::new(None),
            limits: Cell::new(Limits::default()),
            app_revision_base: Cell::new(0),
        }
    }

    fn sh(&self) -> Option<Rc<Shared>> {
        self.shared.borrow().clone()
    }

    /// "Luau 0.748": the VM's version.
    pub fn version() -> String {
        Lua::new()
            .globals()
            .get::<String>("_VERSION")
            .unwrap_or_else(|_| "Luau".to_string())
    }

    /// A fresh VM (a running one is stopped first). The host lives as long as the engine uses
    /// it.
    pub fn start(&self, host: Rc<RefCell<dyn Host>>, limits: Limits) -> Result<(), String> {
        self.stop();
        self.limits.set(limits);
        let shared = env::create(host, limits)?;
        *self.shared.borrow_mut() = Some(shared);
        Ok(())
    }

    /// Ends the VM (everything registered goes).
    pub fn stop(&self) {
        let old = self.shared.borrow_mut().take();
        if let Some(sh) = old {
            // The registrations hold references into the VM: let them go before it closes.
            let gone = std::mem::take(&mut *sh.st.borrow_mut());
            let had = gone.app.has_state();
            self.app_revision_base
                .set(self.app_revision_base.get() + gone.app.revision + i64::from(had));
        }
    }

    pub fn is_started(&self) -> bool {
        self.shared.borrow().is_some()
    }

    pub fn set_limits(&self, limits: Limits) {
        self.limits.set(limits);
        if let Some(sh) = self.sh() {
            sh.limits.set(limits);
        }
    }

    /// Bytes the VM holds now.
    pub fn memory_used(&self) -> i64 {
        self.sh().map_or(0, |sh| sh.lua.used_memory() as i64)
    }

    /// Runs the extension's source once (it registers its commands and views). Loading the same
    /// id again first drops every registration of the previous version; a failed load leaves
    /// nothing registered.
    pub fn load(&self, extension: &Extension) -> CallResult {
        let Some(sh) = self.sh() else {
            return CallResult::failed(Status::Error, NOT_STARTED);
        };
        if sh.st.borrow().running.is_some() {
            return CallResult::failed(Status::Error, BUSY);
        }
        sh.drop_extension(&extension.id);
        let source = source_bytes(extension);
        let name = if extension.name.is_empty() {
            extension.id.clone()
        } else {
            extension.name.clone()
        };
        let env = match sh.make_environment(&extension.id) {
            Ok(env) => env,
            Err(e) => return CallResult::failed(Status::Error, e.to_string()),
        };
        sh.st.borrow_mut().loaded.insert(
            extension.id.clone(),
            Loaded {
                env: env.clone(),
                permissions: extension.permissions.clone(),
                data: extension.data.clone(),
                name: name.clone(),
                settings: Vec::new(),
                modules: Vec::new(),
                module_values: HashMap::new(),
                requiring: Vec::new(),
            },
        );
        let func = sh
            .lua
            .load(&source[..])
            .set_name(format!("={name}"))
            .set_environment(env)
            .set_mode(mlua::chunk::ChunkMode::Text)
            .into_function();
        let func = match func {
            Ok(f) => f,
            Err(e) => {
                let message = error_message(&e);
                sh.drop_extension(&extension.id);
                return CallResult::failed(Status::Error, message);
            }
        };
        sh.st.borrow_mut().loading = true;
        let mut r = sh.run(&extension.id, func, Vec::new());
        sh.st.borrow_mut().loading = false;
        if r.status == Status::Suspended {
            sh.cancel_call(r.call);
            r = CallResult::failed(
                Status::Error,
                format!(
                    "{}: an extension cannot ask a question while it loads",
                    extension.id
                ),
            );
        }
        if r.status != Status::Ok {
            sh.drop_extension(&extension.id);
        }
        r.value = Variant::Null;
        r
    }

    /// Drops an extension (never under a running call of its own).
    pub fn unload(&self, id: &str) {
        let Some(sh) = self.sh() else { return };
        {
            let st = sh.st.borrow();
            if st.running.as_ref().is_some_and(|r| r.extension == id) {
                return;
            }
        }
        sh.drop_extension(id);
    }

    /// The ids of the loaded extensions, sorted.
    pub fn extensions(&self) -> Vec<String> {
        let Some(sh) = self.sh() else {
            return Vec::new();
        };
        let mut ids: Vec<String> = sh.st.borrow().loaded.keys().cloned().collect();
        ids.sort();
        ids
    }

    pub fn is_loaded(&self, id: &str) -> bool {
        self.sh()
            .is_some_and(|sh| sh.st.borrow().loaded.contains_key(id))
    }

    /// Forgets the data files `brulion.data()` read: read again when asked for next. The app
    /// calls it while it is away.
    pub fn drop_data(&self) {
        if let Some(sh) = self.sh() {
            sh.st.borrow_mut().data_files.clear();
        }
    }

    /// The data files held now (tests).
    pub fn held_data_files(&self) -> usize {
        self.sh().map_or(0, |sh| sh.st.borrow().data_files.len())
    }

    // ---- The app (`brulion.app`; docs/EXTENSIONS.md "The app (`brulion.app`)") ---------------------
    /// The UI items extensions contributed (`brulion.app.contribute`) to `slot` ("" = every slot),
    /// by their `order`, then in the order contributed. Dropped with their extension.
    pub fn contributions(&self, slot: &str) -> Vec<Contribution> {
        self.sh()
            .map(|sh| sh.st.borrow().app.contributions_in(slot))
            .unwrap_or_default()
    }

    /// The extensions' overrides of the theme, the first set first (a later one wins per token).
    pub fn themes(&self) -> Vec<ThemeInfo> {
        self.sh()
            .map(|sh| sh.st.borrow().app.themes.clone())
            .unwrap_or_default()
    }

    /// The input rules extensions declared (`brulion.app.inputRule`), the first declared first.
    pub fn input_rules(&self) -> Vec<InputRule> {
        self.sh()
            .map(|sh| sh.st.borrow().app.input_rules.clone())
            .unwrap_or_default()
    }

    /// The styles of blocks by tag extensions declared (`brulion.app.tagStyle`), the first
    /// declared first (a later one wins a tag).
    pub fn tag_styles(&self) -> Vec<TagStyle> {
        self.sh()
            .map(|sh| sh.st.borrow().app.tag_styles.clone())
            .unwrap_or_default()
    }

    /// The built-in views extensions replaced (`brulion.app.replaceView`), the first declared
    /// first.
    pub fn view_replacements(&self) -> Vec<ViewReplacement> {
        self.sh()
            .map(|sh| sh.st.borrow().app.view_replacements.clone())
            .unwrap_or_default()
    }

    /// What the app shows for the built-in view `builtin`: the last replacement declared for it
    /// whose extension has its view; none — the built-in view — otherwise.
    pub fn view_replacement(&self, builtin: &str) -> Option<ViewReplacement> {
        self.sh()?.st.borrow().view_replacement(builtin)
    }

    /// Counts the changes of [`Engine::contributions`], [`Engine::themes`], [`Engine::input_rules`],
    /// [`Engine::tag_styles`] and [`Engine::view_replacements`].
    pub fn app_revision(&self) -> i64 {
        self.app_revision_base.get() + self.sh().map_or(0, |sh| sh.st.borrow().app.revision)
    }

    /// Sorted by extension, then name.
    pub fn commands(&self) -> Vec<CommandInfo> {
        let Some(sh) = self.sh() else {
            return Vec::new();
        };
        let st = sh.st.borrow();
        let mut out: Vec<CommandInfo> = st
            .commands
            .iter()
            .map(|(key, h)| {
                let name = key[h.extension.len() + 1..].to_string();
                CommandInfo {
                    extension: h.extension.clone(),
                    label: if h.label.is_empty() {
                        name.clone()
                    } else {
                        h.label.clone()
                    },
                    name,
                    needs_block: h.needs_block,
                    palette: h.palette,
                    key: h.key.clone(),
                    chat: h.chat,
                }
            })
            .collect();
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    /// Sorted by extension, then name.
    pub fn views(&self) -> Vec<ViewInfo> {
        let Some(sh) = self.sh() else {
            return Vec::new();
        };
        let st = sh.st.borrow();
        let mut out: Vec<ViewInfo> = st
            .views
            .iter()
            .map(|(key, h)| {
                let mut actions: Vec<String> = Vec::new();
                if let Some(table) = &h.actions {
                    for (k, _) in table.pairs::<Value, Value>().flatten() {
                        if let Value::String(s) = k {
                            actions.push(crate::convert::lua_text(&s));
                        }
                    }
                    actions.sort();
                }
                ViewInfo {
                    extension: h.extension.clone(),
                    name: key[h.extension.len() + 1..].to_string(),
                    actions,
                    label: h.label.clone(),
                    icon: h.icon.clone(),
                    panel: h.panel.clone(),
                }
            })
            .collect();
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    /// The events `brulion.on` accepts.
    pub fn hook_events() -> Vec<&'static str> {
        vec![
            "save", "change", "task", "journal", "open", "day", "timer", "route",
        ]
    }

    /// The extension whose call executes now ("" when none): a host function knows whose call
    /// asks.
    pub fn running_extension(&self) -> String {
        self.sh()
            .and_then(|sh| sh.st.borrow().running.as_ref().map(|r| r.extension.clone()))
            .unwrap_or_default()
    }

    /// The hooks of `event` ("" = all), in the order of registration.
    pub fn hooks(&self, event: &str) -> Vec<HookInfo> {
        let Some(sh) = self.sh() else {
            return Vec::new();
        };
        let st = sh.st.borrow();
        st.hooks
            .iter()
            .filter(|(_, h)| event.is_empty() || h.event == event)
            .map(|(id, h)| HookInfo {
                id: *id,
                extension: h.extension.clone(),
                event: h.event.clone(),
            })
            .collect()
    }

    /// Calls a hook with `event` (its one argument); NotFound when it is gone.
    pub fn run_hook(&self, id: i64, event: &VariantMap) -> CallResult {
        let Some(sh) = self.sh() else {
            return CallResult::failed(Status::Error, NOT_STARTED);
        };
        let found = sh
            .st
            .borrow()
            .hooks
            .get(&id)
            .map(|h| (h.extension.clone(), h.func.clone()));
        match found {
            None => CallResult::failed(Status::NotFound, format!("no hook {id}")),
            Some((extension, func)) => sh.call(&extension, func, vec![Variant::Map(event.clone())]),
        }
    }

    pub fn remove_hook(&self, id: i64) {
        if let Some(sh) = self.sh() {
            sh.st.borrow_mut().hooks.remove(&id);
        }
    }

    pub fn run_command(&self, extension: &str, name: &str, ctx: &VariantMap) -> CallResult {
        let Some(sh) = self.sh() else {
            return CallResult::failed(Status::Error, NOT_STARTED);
        };
        let func = sh
            .st
            .borrow()
            .commands
            .get(&format!("{extension}/{name}"))
            .map(|h| h.func.clone());
        match func {
            None => CallResult::failed(Status::NotFound, format!("no command {extension}/{name}")),
            Some(func) => sh.call(extension, func, vec![Variant::Map(ctx.clone())]),
        }
    }

    /// A view: `value` is its node tree (a list of nodes is a column of them).
    pub fn render(&self, extension: &str, view: &str, params: &VariantMap) -> CallResult {
        let Some(sh) = self.sh() else {
            return CallResult::failed(Status::Error, NOT_STARTED);
        };
        let func = sh
            .st
            .borrow()
            .views
            .get(&format!("{extension}/{view}"))
            .map(|h| h.func.clone());
        let Some(func) = func else {
            return CallResult::failed(Status::NotFound, format!("no view {extension}/{view}"));
        };
        let mut r = sh.call(extension, func, vec![Variant::Map(params.clone())]);
        if !r.ok() {
            return r;
        }
        // What a view returns is a node of brulion.ui; a list of nodes is a column of them. Anything
        // else — nothing, a text, a table that is no node — would be drawn as an empty view
        // without a word.
        if matches!(r.value, Variant::List(_)) {
            r.value = vmap([
                ("type", vtext("column")),
                ("children", std::mem::take(&mut r.value)),
            ]);
        } else if !r.value.get("type").is_text() {
            let got = match &r.value {
                Variant::Null => "nothing",
                Variant::Map(_) => "a table that is no brulion.ui node",
                _ => "a value that is no brulion.ui node",
            };
            let name = sh
                .st
                .borrow()
                .loaded
                .get(extension)
                .map(|l| l.name.clone())
                .unwrap_or_default();
            r = CallResult {
                status: Status::Error,
                value: Variant::Null,
                error: format!(
                    "{name}: the view \"{view}\" returned {got} (return brulion.ui.column({{ … }}) or another node of brulion.ui)"
                ),
                call: r.call,
            };
        }
        r
    }

    /// One of the view's actions.
    pub fn act(&self, extension: &str, view: &str, action: &str, args: &VariantMap) -> CallResult {
        let Some(sh) = self.sh() else {
            return CallResult::failed(Status::Error, NOT_STARTED);
        };
        let actions = sh
            .st
            .borrow()
            .views
            .get(&format!("{extension}/{view}"))
            .and_then(|h| h.actions.clone());
        let Some(actions) = actions else {
            return CallResult::failed(
                Status::NotFound,
                format!("no view {extension}/{view} with actions"),
            );
        };
        if sh.st.borrow().running.is_some() {
            return CallResult::failed(Status::Error, BUSY);
        }
        let func = match actions.raw_get::<Value>(action) {
            Ok(Value::Function(f)) => f,
            _ => {
                return CallResult::failed(
                    Status::NotFound,
                    format!("no action {action} in the view {extension}/{view}"),
                );
            }
        };
        sh.run(extension, func, vec![Variant::Map(args.clone())])
    }

    /// Continues the call `call` with the answer to its question.
    pub fn resume_call(&self, call: i64, answer: &Variant) -> CallResult {
        let Some(sh) = self.sh() else {
            return CallResult {
                call,
                ..CallResult::failed(Status::Error, "nothing is waiting for an answer")
            };
        };
        sh.resume(call, answer)
    }

    /// [`Engine::resume_call`] of the newest call waiting on a question (ask / choose / form).
    pub fn resume(&self, answer: &Variant) -> CallResult {
        let newest = self.sh().and_then(|sh| {
            sh.st
                .borrow()
                .waiting
                .iter()
                .rev()
                .find(|(_, w)| w.kind != "ai")
                .map(|(id, _)| *id)
        });
        match newest {
            Some(call) => self.resume_call(call, answer),
            None => CallResult::failed(Status::Error, "nothing is waiting for an answer"),
        }
    }

    /// Runs `code` in the environment of the loaded extension `extension` (its globals, its
    /// `brulion`, its permissions): an expression gives its value ("1 + 1" → 2), statements run
    /// as written. `name` names the code in errors ("console:1: …").
    pub fn evaluate(&self, extension: &str, code: &str, name: &str) -> CallResult {
        let Some(sh) = self.sh() else {
            return CallResult::failed(Status::Error, NOT_STARTED);
        };
        let env = sh.st.borrow().loaded.get(extension).map(|l| l.env.clone());
        let Some(env) = env else {
            return CallResult::failed(Status::NotFound, format!("no extension {extension}"));
        };
        if sh.st.borrow().running.is_some() {
            return CallResult::failed(Status::Error, BUSY);
        }
        let chunk_name = format!("={}", if name.is_empty() { extension } else { name });
        // An expression first ("1 + 1", "brulion.today()"): its value is the result. "return "
        // shares the first line, so the line numbers stay those of the code.
        let expression = format!("return {code}");
        let first = sh
            .lua
            .load(expression.as_str())
            .set_name(chunk_name.clone())
            .set_environment(env.clone())
            .set_mode(mlua::chunk::ChunkMode::Text)
            .into_function();
        let func = match first {
            Ok(f) => Ok(f),
            Err(_) => sh
                .lua
                .load(code)
                .set_name(chunk_name)
                .set_environment(env)
                .set_mode(mlua::chunk::ChunkMode::Text)
                .into_function(),
        };
        match func {
            Ok(func) => sh.run(extension, func, Vec::new()),
            Err(e) => CallResult::failed(Status::Error, error_message(&e)),
        }
    }

    /// Whether a call waits for an answer.
    pub fn is_waiting(&self) -> bool {
        self.sh()
            .is_some_and(|sh| !sh.st.borrow().waiting.is_empty())
    }

    /// A call executes now (a host function is running inside it): no other call may start.
    pub fn is_running(&self) -> bool {
        self.sh().is_some_and(|sh| sh.st.borrow().running.is_some())
    }

    /// The calls waiting for an answer, oldest first.
    pub fn waiting_calls(&self) -> Vec<i64> {
        self.sh()
            .map(|sh| sh.st.borrow().waiting.keys().copied().collect())
            .unwrap_or_default()
    }

    /// Drops a waiting call.
    pub fn cancel_call(&self, call: i64) {
        if let Some(sh) = self.sh() {
            sh.cancel_call(call);
        }
    }

    /// Drops the newest call waiting on a question, if any.
    pub fn cancel(&self) {
        let Some(sh) = self.sh() else { return };
        let newest = sh
            .st
            .borrow()
            .waiting
            .iter()
            .rev()
            .find(|(_, w)| w.kind != "ai")
            .map(|(id, _)| *id);
        if let Some(id) = newest {
            sh.cancel_call(id);
        }
    }

    /// The settings `extension` declared with `brulion.settings`, normalized (see
    /// docs/EXTENSIONS.md "Settings"): `[{key, label, kind, value (the default), step, unit,
    /// min?, max?, options, placeholder, multiline, secret, command, button, icon, tone,
    /// description}]`; empty when none.
    pub fn settings_of(&self, extension: &str) -> Vec<Variant> {
        self.sh()
            .and_then(|sh| {
                sh.st
                    .borrow()
                    .loaded
                    .get(extension)
                    .map(|l| l.settings.clone())
            })
            .unwrap_or_default()
    }

    /// Its settings as `brulion.setting` reads them: each declared one's stored value when it
    /// fits its kind, else its default; values stored without a declaration as they are.
    pub fn setting_values(&self, extension: &str) -> VariantMap {
        self.sh()
            .map(|sh| sh.setting_values(extension))
            .unwrap_or_default()
    }

    /// The extension pages `brulion.require` loaded for `extension` (their paths), in the order
    /// first required: when one of them changes, the extension has to load again.
    pub fn modules_of(&self, extension: &str) -> Vec<String> {
        self.sh()
            .and_then(|sh| {
                sh.st
                    .borrow()
                    .loaded
                    .get(extension)
                    .map(|l| l.modules.clone())
            })
            .unwrap_or_default()
    }

    // ---- Macros and template variables --------------------------------------------------------

    /// Sorted by extension, then name.
    pub fn macros(&self) -> Vec<MacroInfo> {
        let Some(sh) = self.sh() else {
            return Vec::new();
        };
        let st = sh.st.borrow();
        let mut out: Vec<MacroInfo> = st
            .macros
            .iter()
            .map(|(key, m)| MacroInfo {
                extension: m.extension.clone(),
                name: key[m.extension.len() + 1..].to_string(),
                description: m.description.clone(),
                arguments: m.arguments.clone(),
                example: m.example.clone(),
            })
            .collect();
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    pub fn variables(&self) -> Vec<VariableInfo> {
        let Some(sh) = self.sh() else {
            return Vec::new();
        };
        let st = sh.st.borrow();
        let mut out: Vec<VariableInfo> = st
            .variables
            .iter()
            .map(|(key, m)| VariableInfo {
                extension: m.extension.clone(),
                name: key[m.extension.len() + 1..].to_string(),
                description: m.description.clone(),
                arguments: m.arguments.clone(),
            })
            .collect();
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    /// Runs the macro `extension`/`name` with `ctx` (`{args, text, page, path, date?}`) within
    /// `timeout_ms` (≤ the engine's own limit). It cannot wait (a question or `brulion.ai` is an
    /// error) nor write.
    pub fn run_macro(
        &self,
        extension: &str,
        name: &str,
        ctx: &VariantMap,
        timeout_ms: i64,
    ) -> CallResult {
        self.run_contribution(false, extension, name, ctx, timeout_ms)
    }

    /// The same for a template variable (`{args, text, page, path, date, template}`).
    pub fn run_variable(
        &self,
        extension: &str,
        name: &str,
        ctx: &VariantMap,
        timeout_ms: i64,
    ) -> CallResult {
        self.run_contribution(true, extension, name, ctx, timeout_ms)
    }

    fn run_contribution(
        &self,
        variable: bool,
        extension: &str,
        name: &str,
        ctx: &VariantMap,
        timeout_ms: i64,
    ) -> CallResult {
        let Some(sh) = self.sh() else {
            return CallResult::failed(Status::Error, NOT_STARTED);
        };
        let key = format!("{extension}/{name}");
        let func = {
            let st = sh.st.borrow();
            let map = if variable { &st.variables } else { &st.macros };
            map.get(&key).map(|m| m.func.clone())
        };
        let Some(func) = func else {
            return CallResult::failed(
                Status::NotFound,
                if variable {
                    format!("no template variable {extension}/{name}")
                } else {
                    format!("no macro {extension}/{name}")
                },
            );
        };
        if sh.st.borrow().running.is_some() {
            return CallResult::failed(Status::Error, BUSY);
        }
        // A macro is drawn as part of a page: a shorter time limit than a command's, no waiting,
        // no writes (what it shows must not change the notes it is drawn from).
        let own = sh.limits.get();
        sh.limits.set(Limits {
            timeout_ms: timeout_ms.clamp(1, own.timeout_ms.max(1)),
            ..own
        });
        sh.st.borrow_mut().no_writes = true;
        let mut r = sh.call(extension, func, vec![Variant::Map(ctx.clone())]);
        sh.st.borrow_mut().no_writes = false;
        sh.limits.set(own);
        if r.status == Status::Suspended {
            sh.cancel_call(r.call);
            let name = sh
                .st
                .borrow()
                .loaded
                .get(extension)
                .map(|l| l.name.clone())
                .unwrap_or_default();
            r = CallResult {
                status: Status::Error,
                value: Variant::Null,
                error: format!(
                    "{name}: a macro or a template variable cannot wait for a question or for AI"
                ),
                call: r.call,
            };
        }
        r
    }

    /// Notes what the calls from now on read ([`Reads`]), until [`Engine::stop_recording`].
    pub fn start_recording(&self) {
        if let Some(sh) = self.sh() {
            sh.st.borrow_mut().reads = Some(Reads::default());
        }
    }

    pub fn stop_recording(&self) -> Reads {
        self.sh()
            .and_then(|sh| sh.st.borrow_mut().reads.take())
            .unwrap_or_default()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The message of an mlua error as the script sees it (without mlua's own prefix).
pub(crate) fn error_message(error: &mlua::Error) -> String {
    match error {
        mlua::Error::RuntimeError(m) | mlua::Error::MemoryError(m) => m.clone(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::CallbackError { cause, .. } => error_message(cause),
        mlua::Error::WithContext { cause, .. } => error_message(cause),
        other => other.to_string(),
    }
}

impl Shared {
    fn arm(&self) {
        let t = &self.timing;
        t.timed_out.set(false);
        t.out_of_memory.set(false);
        t.yield_tried.set(false);
        t.ticks.set(0);
        let limit = self.limits.get();
        t.deadline_ns
            .set(t.elapsed_ns() + u128::from(limit.timeout_ms.max(0) as u64) * 1_000_000);
        let _ = self.lua.set_memory_limit(if limit.memory_bytes > 0 {
            limit.memory_bytes as usize
        } else {
            0
        });
    }

    fn disarm(&self) {
        self.timing.deadline_ns.set(u128::MAX);
        let _ = self.lua.set_memory_limit(0);
    }

    /// Drops every registration of `extension` (and its waiting calls).
    pub(crate) fn drop_extension(&self, extension: &str) {
        let app_changed = {
            let mut st = self.st.borrow_mut();
            st.commands.retain(|_, h| h.extension != extension);
            st.views.retain(|_, h| h.extension != extension);
            st.hooks.retain(|_, h| h.extension != extension);
            st.macros.retain(|_, m| m.extension != extension);
            st.variables.retain(|_, m| m.extension != extension);
            st.waiting.retain(|_, w| w.extension != extension);
            st.loaded.remove(extension);
            st.app.drop_extension(extension)
        };
        if app_changed {
            self.host.borrow_mut().app_changed(extension);
        }
    }

    pub(crate) fn cancel_call(&self, call: i64) {
        self.st.borrow_mut().waiting.remove(&call);
    }

    /// Starts `func` in a thread of its own as `extension`'s call.
    pub(crate) fn call(&self, extension: &str, func: Function, args: Vec<Variant>) -> CallResult {
        if self.st.borrow().running.is_some() {
            return CallResult::failed(Status::Error, BUSY);
        }
        self.run(extension, func, args)
    }

    pub(crate) fn run(&self, extension: &str, func: Function, args: Vec<Variant>) -> CallResult {
        let thread = match self.lua.create_thread(func) {
            Ok(t) => t,
            Err(e) => return CallResult::failed(Status::Error, error_message(&e)),
        };
        let mut values = Vec::with_capacity(args.len());
        for a in &args {
            match push_variant(&self.lua, a, 0) {
                Ok(v) => values.push(v),
                Err(e) => return CallResult::failed(Status::Error, error_message(&e)),
            }
        }
        self.timing.running.set(thread.to_pointer());
        {
            let mut st = self.st.borrow_mut();
            st.running = Some(Running {
                extension: extension.to_string(),
                call: 0,
            });
            st.asking = None;
        }
        self.arm();
        let result = thread.resume::<MultiValue>(MultiValue::from_vec(values));
        self.finish(&thread, result)
    }

    pub(crate) fn resume(&self, call: i64, answer: &Variant) -> CallResult {
        let waiting = {
            let mut st = self.st.borrow_mut();
            if st.running.is_some() {
                None
            } else if st
                .waiting
                .get(&call)
                .is_some_and(|w| w.thread.status() == ThreadStatus::Resumable)
            {
                st.waiting.remove(&call)
            } else {
                None
            }
        };
        let Some(w) = waiting else {
            return CallResult {
                call,
                ..CallResult::failed(Status::Error, "nothing is waiting for an answer")
            };
        };
        let value = match push_variant(&self.lua, answer, 0) {
            Ok(v) => v,
            Err(e) => return CallResult::failed(Status::Error, error_message(&e)),
        };
        self.timing.running.set(w.thread.to_pointer());
        {
            let mut st = self.st.borrow_mut();
            st.running = Some(Running {
                extension: w.extension.clone(),
                call,
            });
            st.asking = None;
        }
        self.arm();
        let result = w
            .thread
            .resume::<MultiValue>(MultiValue::from_vec(vec![value]));
        self.finish(&w.thread, result)
    }

    /// The call ended, yielded or failed: what it gave.
    fn finish(&self, thread: &Thread, result: mlua::Result<MultiValue>) -> CallResult {
        self.disarm();
        let t = &self.timing;
        t.running.set(std::ptr::null());
        let (extension, call) = {
            let mut st = self.st.borrow_mut();
            let (extension, call) = st
                .running
                .as_ref()
                .map(|r| (r.extension.clone(), r.call))
                .unwrap_or_default();
            // A call that ends (not one that waits for an answer) leaves no module half-required:
            // the next brulion.require of a module it was running when it stopped is no cycle.
            let waits = result.is_ok()
                && thread.status() == ThreadStatus::Resumable
                && st.asking.is_some()
                && !t.timed_out.get()
                && !t.out_of_memory.get();
            if !waits && let Some(l) = st.loaded.get_mut(&extension) {
                l.requiring.clear();
            }
            (extension, call)
        };
        // The call is over: the limits' sticky flags end with it.
        let timed_out = t.timed_out.replace(false);
        let out_of_memory = t.out_of_memory.replace(false);
        let release = |this: &Self| {
            let mut st = this.st.borrow_mut();
            st.running = None;
            st.asking = None;
        };
        if timed_out {
            release(self);
            return CallResult {
                status: Status::Timeout,
                value: Variant::Null,
                error: TIMEOUT.into(),
                call,
            };
        }
        if out_of_memory || matches!(&result, Err(mlua::Error::MemoryError(_))) {
            release(self);
            let _ = self.lua.gc_collect();
            return CallResult {
                status: Status::OutOfMemory,
                value: Variant::Null,
                error: NO_MEMORY.into(),
                call,
            };
        }
        match result {
            Ok(values) => {
                if thread.status() == ThreadStatus::Resumable {
                    let kind = self.st.borrow().asking.clone();
                    if let Some(kind) = kind {
                        let question = values
                            .iter()
                            .next()
                            .and_then(|v| to_variant(v, 0).ok())
                            .unwrap_or(Variant::Null);
                        // The call waits (its thread kept) under a stable id.
                        let mut st = self.st.borrow_mut();
                        let id = if call != 0 {
                            call
                        } else {
                            st.next_call += 1;
                            st.next_call
                        };
                        st.waiting.insert(
                            id,
                            Waiting {
                                thread: thread.clone(),
                                extension,
                                kind,
                            },
                        );
                        st.running = None;
                        st.asking = None;
                        return CallResult {
                            status: Status::Suspended,
                            value: question,
                            error: String::new(),
                            call: id,
                        };
                    }
                    release(self);
                    return CallResult {
                        status: Status::Error,
                        value: Variant::Null,
                        error: "coroutine.yield outside a coroutine".into(),
                        call,
                    };
                }
                let loading = self.st.borrow().loading;
                let mut r = CallResult {
                    status: Status::Ok,
                    value: Variant::Null,
                    error: String::new(),
                    call,
                };
                if !loading && let Some(first) = values.iter().next() {
                    match to_variant(first, 0) {
                        Ok(v) => r.value = v,
                        Err(e) => r = CallResult::failed(Status::Error, e),
                    }
                }
                release(self);
                r
            }
            Err(e) => {
                let message = error_message(&e);
                release(self);
                let overflow = message.contains("stack overflow");
                let message = if overflow {
                    message
                        .split("\nstack traceback:")
                        .next()
                        .unwrap_or("")
                        .to_string()
                } else {
                    message
                };
                CallResult {
                    status: if overflow {
                        Status::StackOverflow
                    } else {
                        Status::Error
                    },
                    value: Variant::Null,
                    error: message,
                    call,
                }
            }
        }
    }
}

/// The interrupt callback's closure: the deadline, the memory flag.
pub(crate) fn interrupt_handler(
    timing: Rc<Timing>,
) -> impl Fn(&Lua) -> mlua::Result<mlua::VmState> + 'static {
    move |lua| {
        let t = &timing;
        if !t.timed_out.get() && !t.out_of_memory.get() {
            // The clock every 16th safepoint.
            let n = t.ticks.get().wrapping_add(1);
            t.ticks.set(n);
            if n & 15 != 0 || t.elapsed_ns() <= t.deadline_ns.get() {
                return Ok(mlua::VmState::Continue);
            }
            t.timed_out.set(true);
        }
        // Over: the thread the host resumed is yielded — a yield does not unwind, so no pcall on
        // its stack ever sees it — and wherever a yield is impossible (a coroutine of the script,
        // a library callback, the pattern matcher) an error is raised, again at every following
        // safepoint, until it reaches that thread.
        if lua.current_thread().to_pointer() == t.running.get() && !t.yield_tried.get() {
            t.yield_tried.set(true);
            return Ok(mlua::VmState::Yield);
        }
        Err(mlua::Error::runtime(if t.timed_out.get() {
            TIMEOUT
        } else {
            NO_MEMORY
        }))
    }
}
