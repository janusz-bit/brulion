//! Sandboxed WebAssembly plugin engine over [`wasmi`].
//!
//! Each loaded WASM plugin runs inside its own [`wasmi::Store`] with:
//! - isolated linear memory bounded by [`StoreLimitsBuilder`] (default 64 MiB),
//! - unbypassable instruction budget via [`wasmi`] fuel metering (maps to [`Status::Timeout`]),
//! - zero WASI imports (only `brulion.host_call` and `brulion.host_read_result`),
//! - resumable calls (`TypedResumableCall`) for suspending operations (`ask`, `choose`, `form`, `ai`).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::rc::Rc;

use brulion_extensions::appapi::{Contribution, InputRule, TagStyle, ViewReplacement};
use brulion_extensions::{
    CallResult, CommandInfo, DataValue, HookInfo, Host, MacroInfo, Reads, Status, ThemeInfo,
    VariableInfo, Variant, VariantExt, VariantMap, ViewInfo, vmap, vtext,
};
use serde_json::Value as JsonValue;
use wasmi::errors::HostError;
use wasmi::{
    Caller, Config, Engine as WasmiEngine, Error as WasmiError, Instance, Linker, Memory, Module,
    Store, StoreLimits, StoreLimitsBuilder, TypedFunc, TypedResumableCall,
    TypedResumableCallHostTrap, Val,
};

use crate::abi::{
    ABI_VERSION, CallRequest, CallResponse, EXPORT_ABI_VERSION, EXPORT_ALLOC, EXPORT_CALL,
    EXPORT_DEALLOC, EXPORT_MANIFEST, EXPORT_MEMORY, HOST_CALL_FN, HOST_MODULE, HOST_READ_RESULT_FN,
    HOST_STATUS_ERR, HOST_STATUS_OK, MAX_IPC_BYTES, PluginManifest, json_to_variant, pack_u32_pair,
    unpack_u32_pair, variant_map_to_json, variant_to_json,
};
use crate::host_dispatch::{
    AppState, DispatchCtx, HostOutcome, dispatch_host_call, effective_settings,
};

const NOT_STARTED: &str = "the WASM plugin engine is not started";
const BUSY: &str = "the WASM plugin engine is busy: a call is already running";
const TIMEOUT: &str = "timeout: the WASM plugin exceeded its instruction budget";
const NO_MEMORY: &str = "not enough memory";

fn failed(status: Status, error: impl Into<String>) -> CallResult {
    CallResult {
        status,
        value: Variant::Null,
        error: error.into(),
        call: 0,
    }
}

/// Default fuel budget per call (~500M WASM instructions; handles cold bulk JSON IPC such as
/// `exercises.json` and large notebooks while still terminating hostile infinite loops quickly).
pub const DEFAULT_CALL_FUEL: u64 = 500_000_000;
/// Tighter fuel budget for inline macros and template variables.
pub const DEFAULT_MACRO_FUEL: u64 = 50_000_000;

/// Resource limits enforced on every WASM plugin instance and call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WasmLimits {
    /// Maximum instructions (`wasmi` fuel) per call, load, or resume.
    pub fuel: u64,
    /// Maximum linear memory bytes per plugin instance.
    pub memory_bytes: usize,
    /// Maximum table elements per plugin instance.
    pub table_elements: usize,
}

impl Default for WasmLimits {
    fn default() -> Self {
        Self {
            fuel: DEFAULT_CALL_FUEL,
            memory_bytes: 64 << 20,
            table_elements: 10_000,
        }
    }
}

/// A WASM plugin to load into [`WasmEngine`].
#[derive(Debug, Clone, Default)]
pub struct WasmPlugin {
    /// Stable identifier (e.g. `"nawyki"`, `"silownia"`, `"my-plugin"`).
    pub id: String,
    /// Display name used in error messages (defaults to `id`).
    pub name: String,
    /// Raw WebAssembly binary bytes (`.wasm`).
    pub bytes: Vec<u8>,
    /// Granted permissions (`"write"`, `"ai"`, `"app"`).
    pub permissions: Vec<String>,
    /// Bundled read-only data accessible via `brulion.data(...)`.
    pub data: BTreeMap<String, DataValue>,
}

impl WasmPlugin {
    pub fn new(id: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            id: id.into(),
            bytes,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    #[must_use]
    pub fn permissions<S: Into<String>>(mut self, perms: impl IntoIterator<Item = S>) -> Self {
        self.permissions = perms.into_iter().map(Into::into).collect();
        self
    }
}

/// Sentinel host error returned to `wasmi` when a plugin calls `ask`, `choose`, `form`, or `ai`.
#[derive(Debug, Clone)]
struct SuspendTrap {
    kind: String,
}

impl fmt::Display for SuspendTrap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "suspended waiting for {}", self.kind)
    }
}

impl HostError for SuspendTrap {}

/// Shared engine state reachable from host callbacks across all loaded plugin stores.
struct EngineShared {
    host: Rc<RefCell<dyn Host>>,
    data_cache: RefCell<HashMap<String, Variant>>,
    reads: RefCell<Option<Reads>>,
    app: RefCell<AppState>,
}

/// Per-plugin store data owned by each `wasmi::Store`.
struct PluginStoreData {
    plugin_id: String,
    permissions: Vec<String>,
    data: BTreeMap<String, DataValue>,
    settings_decl: Vec<Variant>,
    known_views: Vec<String>,
    shared: Rc<EngineShared>,
    limits: StoreLimits,
    response_buf: Vec<u8>,
    pending_suspend: Option<(String, Variant)>,
    no_writes: bool,
    loading: bool,
}

struct LoadedPlugin {
    name: String,
    permissions: Vec<String>,
    data: BTreeMap<String, DataValue>,
    module: Module,
    manifest: PluginManifest,
    store: Store<PluginStoreData>,
    memory: Memory,
    alloc: TypedFunc<i32, i32>,
    dealloc: Option<TypedFunc<(i32, i32), ()>>,
    call_fn: TypedFunc<(i32, i32), i64>,
    poisoned: bool,
}

struct CallMeta<'a> {
    plugin_id: &'a str,
    existing_call_id: i64,
    expect_view_tree: bool,
    view_name: &'a str,
    req_ptr: i32,
    req_len: i32,
}
struct WaitingCall {
    plugin_id: String,
    kind: String,
    expect_view_tree: bool,
    view_name: String,
    req_ptr: i32,
    req_len: i32,
    handle: TypedResumableCallHostTrap<i64>,
}

struct ActiveRuntime {
    wasmi_engine: WasmiEngine,
    shared: Rc<EngineShared>,
    plugins: BTreeMap<String, LoadedPlugin>,
    waiting: BTreeMap<i64, WaitingCall>,
    next_call: i64,
    running: bool,
    limits: WasmLimits,
}

/// Pure-Rust sandboxed WebAssembly plugin engine.
pub struct WasmEngine {
    runtime: RefCell<Option<ActiveRuntime>>,
    limits: Cell<WasmLimits>,
    app_revision_base: Cell<i64>,
}

impl fmt::Debug for WasmEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WasmEngine")
            .field("started", &self.is_started())
            .field("limits", &self.limits.get())
            .finish()
    }
}

impl Default for WasmEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Creates a fuel-metered `Send + Sync` [`WasmiEngine`] suitable for caching compiled modules
/// across invocations on both native hosts and `wasm32`.
pub fn new_wasmi_engine() -> WasmiEngine {
    let mut cfg = Config::default();
    cfg.consume_fuel(true);
    WasmiEngine::new(&cfg)
}

/// Validates and compiles a `.wasm` binary into a `Send + Sync` reusable [`Module`].
pub fn compile_module(
    wasmi_engine: &WasmiEngine,
    id: &str,
    bytes: &[u8],
) -> Result<Module, String> {
    if bytes.len() < 8 || &bytes[..4] != b"\0asm" {
        return Err(format!("{id}: invalid WebAssembly binary"));
    }
    Module::new(wasmi_engine, bytes).map_err(|e| format!("{id}: invalid WASM module: {e}"))
}

impl WasmEngine {
    pub fn new() -> Self {
        Self {
            runtime: RefCell::new(None),
            limits: Cell::new(WasmLimits::default()),
            app_revision_base: Cell::new(0),
        }
    }

    /// Returns the runtime version string (`"wasmi 2.0 (ABI v1)"`).
    pub fn version() -> String {
        format!("wasmi 2.0 (ABI v{ABI_VERSION})")
    }

    pub fn is_started(&self) -> bool {
        self.runtime.borrow().is_some()
    }

    /// Starts a fresh WASM plugin runtime over `host`.
    pub fn start(&self, host: Rc<RefCell<dyn Host>>, limits: WasmLimits) -> Result<(), String> {
        self.start_with_engine(new_wasmi_engine(), host, limits)
    }

    /// Starts a WASM plugin runtime over `host` reusing a shared fuel-metered [`WasmiEngine`].
    pub fn start_with_engine(
        &self,
        wasmi_engine: WasmiEngine,
        host: Rc<RefCell<dyn Host>>,
        limits: WasmLimits,
    ) -> Result<(), String> {
        self.stop();
        self.limits.set(limits);
        let shared = Rc::new(EngineShared {
            host,
            data_cache: RefCell::new(HashMap::new()),
            reads: RefCell::new(None),
            app: RefCell::new(AppState::default()),
        });
        *self.runtime.borrow_mut() = Some(ActiveRuntime {
            wasmi_engine,
            shared,
            plugins: BTreeMap::new(),
            waiting: BTreeMap::new(),
            next_call: 0,
            running: false,
            limits,
        });
        Ok(())
    }

    /// Stops the runtime and drops all loaded plugins.
    pub fn stop(&self) {
        if let Some(rt) = self.runtime.borrow_mut().take() {
            let app = rt.shared.app.borrow();
            let had = app.has_state();
            self.app_revision_base
                .set(self.app_revision_base.get() + app.revision + i64::from(had));
        }
    }

    pub fn set_limits(&self, limits: WasmLimits) {
        self.limits.set(limits);
        if let Some(rt) = self.runtime.borrow_mut().as_mut() {
            rt.limits = limits;
        }
    }

    /// Loads (or reloads) a WASM plugin into its own isolated store and reads its manifest.
    pub fn load(&self, plugin: &WasmPlugin) -> CallResult {
        let module = {
            let guard = self.runtime.borrow();
            let Some(rt) = guard.as_ref() else {
                return failed(Status::Error, NOT_STARTED);
            };
            if rt.running {
                return failed(Status::Error, BUSY);
            }
            match compile_module(&rt.wasmi_engine, &plugin.id, &plugin.bytes) {
                Ok(m) => m,
                Err(e) => return failed(Status::Error, e),
            }
        };
        self.load_compiled(plugin, module)
    }

    /// Loads (or reloads) a pre-compiled [`Module`] into its own isolated store and reads its manifest.
    pub fn load_compiled(&self, plugin: &WasmPlugin, module: Module) -> CallResult {
        let mut guard = self.runtime.borrow_mut();
        let Some(rt) = guard.as_mut() else {
            return failed(Status::Error, NOT_STARTED);
        };
        if rt.running {
            return failed(Status::Error, BUSY);
        }
        rt.drop_plugin(&plugin.id);

        let store_limits = StoreLimitsBuilder::new()
            .memory_size(rt.limits.memory_bytes)
            .table_elements(rt.limits.table_elements)
            .instances(16)
            .memories(4)
            .tables(16)
            .build();

        let name = if plugin.name.is_empty() {
            plugin.id.clone()
        } else {
            plugin.name.clone()
        };

        let store_data = PluginStoreData {
            plugin_id: plugin.id.clone(),
            permissions: plugin.permissions.clone(),
            data: plugin.data.clone(),
            settings_decl: Vec::new(),
            known_views: Vec::new(),
            shared: rt.shared.clone(),
            limits: store_limits,
            response_buf: Vec::new(),
            pending_suspend: None,
            no_writes: false,
            loading: true,
        };

        let mut store = Store::new(&rt.wasmi_engine, store_data);
        store.limiter(|data| &mut data.limits);
        if let Err(e) = store.set_fuel(rt.limits.fuel) {
            return failed(Status::Error, format!("fuel setup failed: {e}"));
        }

        let mut linker = <Linker<PluginStoreData>>::new(&rt.wasmi_engine);
        if let Err(e) = define_host_imports(&mut linker) {
            return failed(Status::Error, format!("host linker error: {e}"));
        }

        rt.running = true;
        let instance: Instance = match linker.instantiate_and_start(&mut store, &module) {
            Ok(inst) => inst,
            Err(e) => {
                rt.running = false;
                return map_wasmi_error(&name, &e);
            }
        };

        let Some(memory) = instance.get_memory(&store, EXPORT_MEMORY) else {
            rt.running = false;
            return failed(
                Status::Error,
                format!("{name}: WASM plugin must export `{EXPORT_MEMORY}`"),
            );
        };
        let alloc = match instance.get_typed_func::<i32, i32>(&store, EXPORT_ALLOC) {
            Ok(f) => f,
            Err(e) => {
                rt.running = false;
                return failed(
                    Status::Error,
                    format!("{name}: missing `{EXPORT_ALLOC}` export: {e}"),
                );
            }
        };
        let dealloc = instance
            .get_typed_func::<(i32, i32), ()>(&store, EXPORT_DEALLOC)
            .ok();
        let manifest_fn = match instance.get_typed_func::<(), i64>(&store, EXPORT_MANIFEST) {
            Ok(f) => f,
            Err(e) => {
                rt.running = false;
                return failed(
                    Status::Error,
                    format!("{name}: missing `{EXPORT_MANIFEST}` export: {e}"),
                );
            }
        };
        let call_fn = match instance.get_typed_func::<(i32, i32), i64>(&store, EXPORT_CALL) {
            Ok(f) => f,
            Err(e) => {
                rt.running = false;
                return failed(
                    Status::Error,
                    format!("{name}: missing `{EXPORT_CALL}` export: {e}"),
                );
            }
        };

        if let Ok(abi_fn) = instance.get_typed_func::<(), i32>(&store, EXPORT_ABI_VERSION) {
            match abi_fn.call(&mut store, ()) {
                Ok(ver) if ver == ABI_VERSION => {}
                Ok(ver) => {
                    rt.running = false;
                    return failed(
                        Status::Error,
                        format!(
                            "{name}: unsupported WASM plugin ABI version {ver} (expected {ABI_VERSION})"
                        ),
                    );
                }
                Err(e) => {
                    rt.running = false;
                    return map_wasmi_error(&name, &e);
                }
            }
        }

        // Read manifest (allow read-only host calls such as uiLang/lang while loading).
        let packed = match manifest_fn.call(&mut store, ()) {
            Ok(p) => p,
            Err(e) => {
                rt.running = false;
                rt.drop_plugin(&plugin.id);
                return map_wasmi_error(&name, &e);
            }
        };
        store.data_mut().loading = false;
        rt.running = false;

        let manifest_bytes = match read_guest_packed(&mut store, memory, dealloc, packed) {
            Ok(b) => b,
            Err(e) => {
                rt.drop_plugin(&plugin.id);
                return failed(Status::Error, format!("{name}: {e}"));
            }
        };
        let manifest: PluginManifest = match serde_json::from_slice(&manifest_bytes) {
            Ok(m) => m,
            Err(e) => {
                rt.drop_plugin(&plugin.id);
                return failed(Status::Error, format!("{name}: invalid manifest JSON: {e}"));
            }
        };

        let mut settings_decl = Vec::new();
        for s in &manifest.settings {
            if let Ok(v) = json_to_variant(s) {
                settings_decl.push(v);
            }
        }
        store.data_mut().settings_decl = settings_decl;
        store.data_mut().known_views = manifest.views.iter().map(|v| v.name.clone()).collect();

        rt.plugins.insert(
            plugin.id.clone(),
            LoadedPlugin {
                name,
                permissions: plugin.permissions.clone(),
                data: plugin.data.clone(),
                module,
                manifest,
                store,
                memory,
                alloc,
                dealloc,
                call_fn,
                poisoned: false,
            },
        );

        CallResult {
            status: Status::Ok,
            value: Variant::Null,
            error: String::new(),
            call: 0,
        }
    }

    pub fn unload(&self, id: &str) {
        if let Some(rt) = self.runtime.borrow_mut().as_mut()
            && !rt.running
        {
            rt.drop_plugin(id);
        }
    }

    pub fn plugins(&self) -> Vec<String> {
        self.runtime
            .borrow()
            .as_ref()
            .map(|rt| rt.plugins.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn is_loaded(&self, id: &str) -> bool {
        self.runtime
            .borrow()
            .as_ref()
            .is_some_and(|rt| rt.plugins.contains_key(id))
    }

    pub fn manifest_of(&self, id: &str) -> Option<PluginManifest> {
        self.runtime
            .borrow()
            .as_ref()
            .and_then(|rt| rt.plugins.get(id).map(|p| p.manifest.clone()))
    }

    pub fn permissions_of(&self, id: &str) -> Vec<String> {
        self.runtime
            .borrow()
            .as_ref()
            .and_then(|rt| rt.plugins.get(id).map(|p| p.permissions.clone()))
            .unwrap_or_default()
    }

    pub fn drop_data(&self) {
        if let Some(rt) = self.runtime.borrow().as_ref() {
            rt.shared.data_cache.borrow_mut().clear();
        }
    }

    pub fn commands(&self) -> Vec<CommandInfo> {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (id, p) in &rt.plugins {
            for c in &p.manifest.commands {
                out.push(CommandInfo {
                    extension: id.clone(),
                    name: c.name.clone(),
                    label: if c.label.is_empty() {
                        c.name.clone()
                    } else {
                        c.label.clone()
                    },
                    needs_block: c.block,
                    palette: c.palette,
                    key: c.key.clone(),
                    chat: c.chat,
                });
            }
        }
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    pub fn views(&self) -> Vec<ViewInfo> {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (id, p) in &rt.plugins {
            for v in &p.manifest.views {
                let mut actions = v.actions.clone();
                actions.sort();
                out.push(ViewInfo {
                    extension: id.clone(),
                    name: v.name.clone(),
                    actions,
                    label: v.label.clone(),
                    icon: v.icon.clone(),
                    panel: v.panel.clone(),
                });
            }
        }
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    pub fn hooks(&self, event: &str) -> Vec<HookInfo> {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut idx = 1i64;
        for (id, p) in &rt.plugins {
            for ev in &p.manifest.hooks {
                if event.is_empty() || ev == event {
                    out.push(HookInfo {
                        id: idx,
                        extension: id.clone(),
                        event: ev.clone(),
                    });
                }
                idx += 1;
            }
        }
        out
    }

    pub fn macros(&self) -> Vec<MacroInfo> {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (id, p) in &rt.plugins {
            for m in &p.manifest.macros {
                out.push(MacroInfo {
                    extension: id.clone(),
                    name: m.name.clone(),
                    description: m.description.clone(),
                    arguments: m.args.clone(),
                    example: m.example.clone(),
                });
            }
        }
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    pub fn variables(&self) -> Vec<VariableInfo> {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (id, p) in &rt.plugins {
            for v in &p.manifest.variables {
                out.push(VariableInfo {
                    extension: id.clone(),
                    name: v.name.clone(),
                    description: v.description.clone(),
                    arguments: v.args.clone(),
                });
            }
        }
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    pub fn settings_of(&self, id: &str) -> Vec<Variant> {
        self.runtime
            .borrow()
            .as_ref()
            .and_then(|rt| {
                rt.plugins
                    .get(id)
                    .map(|p| p.store.data().settings_decl.clone())
            })
            .unwrap_or_default()
    }

    pub fn setting_values(&self, id: &str) -> VariantMap {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return VariantMap::new();
        };
        let Some(p) = rt.plugins.get(id) else {
            return VariantMap::new();
        };
        effective_settings(&rt.shared.host, id, &p.store.data().settings_decl)
    }

    pub fn contributions(&self, slot: &str) -> Vec<Contribution> {
        self.runtime
            .borrow()
            .as_ref()
            .map(|rt| rt.shared.app.borrow().contributions_in(slot))
            .unwrap_or_default()
    }

    pub fn themes(&self) -> Vec<ThemeInfo> {
        self.runtime
            .borrow()
            .as_ref()
            .map(|rt| rt.shared.app.borrow().themes.clone())
            .unwrap_or_default()
    }

    pub fn input_rules(&self) -> Vec<InputRule> {
        self.runtime
            .borrow()
            .as_ref()
            .map(|rt| rt.shared.app.borrow().input_rules.clone())
            .unwrap_or_default()
    }

    pub fn tag_styles(&self) -> Vec<TagStyle> {
        self.runtime
            .borrow()
            .as_ref()
            .map(|rt| rt.shared.app.borrow().tag_styles.clone())
            .unwrap_or_default()
    }

    pub fn view_replacements(&self) -> Vec<ViewReplacement> {
        self.runtime
            .borrow()
            .as_ref()
            .map(|rt| rt.shared.app.borrow().view_replacements.clone())
            .unwrap_or_default()
    }

    pub fn app_revision(&self) -> i64 {
        self.app_revision_base.get()
            + self
                .runtime
                .borrow()
                .as_ref()
                .map_or(0, |rt| rt.shared.app.borrow().revision)
    }

    // ---- Execution ----------------------------------------------------------------------------

    pub fn run_command(&self, plugin_id: &str, name: &str, ctx: &VariantMap) -> CallResult {
        self.invoke(
            plugin_id,
            CallRequest {
                kind: "command".into(),
                name: name.into(),
                action: String::new(),
                params: variant_map_to_json(ctx),
            },
            false,
            false,
            None,
        )
    }

    pub fn render(&self, plugin_id: &str, view: &str, params: &VariantMap) -> CallResult {
        self.invoke(
            plugin_id,
            CallRequest {
                kind: "view".into(),
                name: view.into(),
                action: String::new(),
                params: variant_map_to_json(params),
            },
            false,
            true,
            None,
        )
    }

    pub fn act(&self, plugin_id: &str, view: &str, action: &str, args: &VariantMap) -> CallResult {
        self.invoke(
            plugin_id,
            CallRequest {
                kind: "action".into(),
                name: view.into(),
                action: action.into(),
                params: variant_map_to_json(args),
            },
            false,
            false,
            None,
        )
    }

    pub fn run_hook(&self, plugin_id: &str, event: &str, payload: &VariantMap) -> CallResult {
        self.invoke(
            plugin_id,
            CallRequest {
                kind: "hook".into(),
                name: event.into(),
                action: String::new(),
                params: variant_map_to_json(payload),
            },
            false,
            false,
            None,
        )
    }

    pub fn run_macro(
        &self,
        plugin_id: &str,
        name: &str,
        ctx: &VariantMap,
        fuel: Option<u64>,
    ) -> CallResult {
        self.invoke(
            plugin_id,
            CallRequest {
                kind: "macro".into(),
                name: name.into(),
                action: String::new(),
                params: variant_map_to_json(ctx),
            },
            true,
            false,
            Some(fuel.unwrap_or(DEFAULT_MACRO_FUEL)),
        )
    }

    pub fn run_variable(
        &self,
        plugin_id: &str,
        name: &str,
        ctx: &VariantMap,
        fuel: Option<u64>,
    ) -> CallResult {
        self.invoke(
            plugin_id,
            CallRequest {
                kind: "variable".into(),
                name: name.into(),
                action: String::new(),
                params: variant_map_to_json(ctx),
            },
            true,
            false,
            Some(fuel.unwrap_or(DEFAULT_MACRO_FUEL)),
        )
    }

    pub fn is_waiting(&self) -> bool {
        self.runtime
            .borrow()
            .as_ref()
            .is_some_and(|rt| !rt.waiting.is_empty())
    }

    pub fn waiting_calls(&self) -> Vec<i64> {
        self.runtime
            .borrow()
            .as_ref()
            .map(|rt| rt.waiting.keys().copied().collect())
            .unwrap_or_default()
    }

    pub fn cancel_call(&self, call: i64) {
        if let Some(rt) = self.runtime.borrow_mut().as_mut() {
            rt.waiting.remove(&call);
        }
    }

    pub fn cancel(&self) {
        if let Some(rt) = self.runtime.borrow_mut().as_mut() {
            let newest = rt
                .waiting
                .iter()
                .rev()
                .find(|(_, w)| w.kind != "ai")
                .map(|(id, _)| *id);
            if let Some(id) = newest {
                rt.waiting.remove(&id);
            }
        }
    }

    /// Resumes the newest waiting question (`ask`/`choose`/`form`).
    pub fn resume(&self, answer: &Variant) -> CallResult {
        let newest = self.runtime.borrow().as_ref().and_then(|rt| {
            rt.waiting
                .iter()
                .rev()
                .find(|(_, w)| w.kind != "ai")
                .map(|(id, _)| *id)
        });
        match newest {
            Some(call) => self.resume_call(call, answer),
            None => failed(Status::Error, "nothing is waiting for an answer"),
        }
    }

    /// Resumes a suspended call `call` with `answer`.
    pub fn resume_call(&self, call: i64, answer: &Variant) -> CallResult {
        let mut guard = self.runtime.borrow_mut();
        let Some(rt) = guard.as_mut() else {
            return CallResult {
                call,
                ..failed(Status::Error, NOT_STARTED)
            };
        };
        if rt.running {
            return CallResult {
                call,
                ..failed(Status::Error, BUSY)
            };
        }
        let Some(waiting) = rt.waiting.remove(&call) else {
            return CallResult {
                call,
                ..failed(Status::Error, "nothing is waiting for an answer")
            };
        };
        let Some(plugin) = rt.plugins.get_mut(&waiting.plugin_id) else {
            return CallResult {
                call,
                ..failed(Status::NotFound, format!("no plugin {}", waiting.plugin_id))
            };
        };

        let answer_json = match serde_json::to_vec(&variant_to_json(answer)) {
            Ok(b) => b,
            Err(e) => {
                return CallResult {
                    call,
                    ..failed(Status::Error, format!("invalid resume answer: {e}"))
                };
            }
        };
        let len = answer_json.len() as u32;
        plugin.store.data_mut().response_buf = answer_json;
        plugin.store.data_mut().pending_suspend = None;
        if let Err(e) = plugin.store.set_fuel(rt.limits.fuel) {
            return CallResult {
                call,
                ..failed(Status::Error, format!("fuel setup failed: {e}"))
            };
        }

        let packed_answer = pack_u32_pair(HOST_STATUS_OK, len);
        rt.running = true;
        let resumed = waiting
            .handle
            .resume(&mut plugin.store, &[Val::I64(packed_answer)]);
        rt.running = false;

        rt.finish_resumable(
            CallMeta {
                plugin_id: &waiting.plugin_id,
                existing_call_id: call,
                expect_view_tree: waiting.expect_view_tree,
                view_name: &waiting.view_name,
                req_ptr: waiting.req_ptr,
                req_len: waiting.req_len,
            },
            resumed,
        )
    }

    pub fn start_recording(&self) {
        if let Some(rt) = self.runtime.borrow().as_ref() {
            *rt.shared.reads.borrow_mut() = Some(Reads::default());
        }
    }

    pub fn stop_recording(&self) -> Reads {
        self.runtime
            .borrow()
            .as_ref()
            .and_then(|rt| rt.shared.reads.borrow_mut().take())
            .unwrap_or_default()
    }

    fn invoke(
        &self,
        plugin_id: &str,
        req: CallRequest,
        no_writes: bool,
        expect_view_tree: bool,
        fuel_override: Option<u64>,
    ) -> CallResult {
        let mut guard = self.runtime.borrow_mut();
        let Some(rt) = guard.as_mut() else {
            return failed(Status::Error, NOT_STARTED);
        };
        if rt.running {
            return failed(Status::Error, BUSY);
        }
        if rt.plugins.get(plugin_id).is_some_and(|p| p.poisoned)
            && let Err(e) = rt.reinstantiate(plugin_id)
        {
            return failed(Status::Error, e);
        }
        let Some(plugin) = rt.plugins.get_mut(plugin_id) else {
            return failed(Status::NotFound, format!("no plugin {plugin_id}"));
        };

        // Check registration exists before invoking.
        let found = match req.kind.as_str() {
            "command" => plugin.manifest.commands.iter().any(|c| c.name == req.name),
            "view" => plugin.manifest.views.iter().any(|v| v.name == req.name),
            "action" => plugin
                .manifest
                .views
                .iter()
                .find(|v| v.name == req.name)
                .is_some_and(|v| v.actions.iter().any(|a| a == &req.action)),
            "hook" => plugin.manifest.hooks.iter().any(|h| h == &req.name),
            "macro" => plugin.manifest.macros.iter().any(|m| m.name == req.name),
            "variable" => plugin.manifest.variables.iter().any(|v| v.name == req.name),
            _ => false,
        };
        if !found {
            let what = if req.kind == "action" {
                format!("no action {} in view {plugin_id}/{}", req.action, req.name)
            } else {
                format!("no {} {plugin_id}/{}", req.kind, req.name)
            };
            return failed(Status::NotFound, what);
        }

        let view_name = req.name.clone();
        let req_bytes = match serde_json::to_vec(&req) {
            Ok(b) => b,
            Err(e) => return failed(Status::Error, format!("serialization failed: {e}")),
        };
        if req_bytes.len() > MAX_IPC_BYTES {
            return failed(Status::Error, "request payload exceeds maximum size");
        }

        let fuel = fuel_override.unwrap_or(rt.limits.fuel).min(rt.limits.fuel);
        if let Err(e) = plugin.store.set_fuel(fuel) {
            return failed(Status::Error, format!("fuel setup failed: {e}"));
        }
        plugin.store.data_mut().no_writes = no_writes;
        plugin.store.data_mut().pending_suspend = None;
        plugin.store.data_mut().response_buf.clear();

        rt.running = true;
        let ptr =
            match write_guest_bytes(&mut plugin.store, plugin.memory, plugin.alloc, &req_bytes) {
                Ok(p) => p,
                Err(e) => {
                    plugin.store.data_mut().no_writes = false;
                    rt.running = false;
                    return failed(Status::Error, format!("{}: {e}", plugin.name));
                }
            };

        let req_len = req_bytes.len() as i32;
        let call_res = plugin
            .call_fn
            .call_resumable(&mut plugin.store, (ptr, req_len));
        plugin.store.data_mut().no_writes = false;
        rt.running = false;

        rt.finish_resumable(
            CallMeta {
                plugin_id,
                existing_call_id: 0,
                expect_view_tree,
                view_name: &view_name,
                req_ptr: ptr,
                req_len,
            },
            call_res,
        )
    }
}

impl ActiveRuntime {
    fn drop_plugin(&mut self, id: &str) {
        self.waiting.retain(|_, w| w.plugin_id != id);
        self.plugins.remove(id);
        let changed = self.shared.app.borrow_mut().drop_plugin(id);
        if changed {
            self.shared.host.borrow_mut().app_changed(id);
        }
    }

    /// Reinstantiates a poisoned plugin store from its already-compiled [`wasmi::Module`] so a
    /// previous trap or `OutOfFuel` never leaves guest `RefCell` state permanently wedged.
    fn reinstantiate(&mut self, id: &str) -> Result<(), String> {
        let Some(old) = self.plugins.get(id) else {
            return Err(format!("no plugin {id}"));
        };
        let module = old.module.clone();
        let name = old.name.clone();
        let permissions = old.permissions.clone();
        let data = old.data.clone();
        let settings_decl = old.store.data().settings_decl.clone();
        let known_views = old.store.data().known_views.clone();
        let manifest = old.manifest.clone();

        let store_limits = StoreLimitsBuilder::new()
            .memory_size(self.limits.memory_bytes)
            .table_elements(self.limits.table_elements)
            .instances(16)
            .memories(4)
            .tables(16)
            .build();
        let store_data = PluginStoreData {
            plugin_id: id.to_string(),
            permissions: permissions.clone(),
            data: data.clone(),
            settings_decl,
            known_views,
            shared: self.shared.clone(),
            limits: store_limits,
            response_buf: Vec::new(),
            pending_suspend: None,
            no_writes: false,
            loading: false,
        };
        let mut store = Store::new(&self.wasmi_engine, store_data);
        store.limiter(|d| &mut d.limits);
        store
            .set_fuel(self.limits.fuel)
            .map_err(|e| format!("fuel setup failed: {e}"))?;
        let mut linker = <Linker<PluginStoreData>>::new(&self.wasmi_engine);
        define_host_imports(&mut linker).map_err(|e| format!("host linker error: {e}"))?;
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|e| format!("{name}: reinstantiate failed: {e}"))?;
        let memory = instance
            .get_memory(&store, EXPORT_MEMORY)
            .ok_or_else(|| format!("{name}: missing `{EXPORT_MEMORY}`"))?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&store, EXPORT_ALLOC)
            .map_err(|e| format!("{name}: missing `{EXPORT_ALLOC}`: {e}"))?;
        let dealloc = instance
            .get_typed_func::<(i32, i32), ()>(&store, EXPORT_DEALLOC)
            .ok();
        let call_fn = instance
            .get_typed_func::<(i32, i32), i64>(&store, EXPORT_CALL)
            .map_err(|e| format!("{name}: missing `{EXPORT_CALL}`: {e}"))?;

        self.waiting.retain(|_, w| w.plugin_id != id);
        self.plugins.insert(
            id.to_string(),
            LoadedPlugin {
                name,
                permissions,
                data,
                module,
                manifest,
                store,
                memory,
                alloc,
                dealloc,
                call_fn,
                poisoned: false,
            },
        );
        Ok(())
    }

    fn finish_resumable(
        &mut self,
        meta: CallMeta<'_>,
        result: Result<TypedResumableCall<i64>, WasmiError>,
    ) -> CallResult {
        let CallMeta {
            plugin_id,
            existing_call_id,
            expect_view_tree,
            view_name,
            req_ptr,
            req_len,
        } = meta;
        let Some(plugin) = self.plugins.get_mut(plugin_id) else {
            return failed(Status::NotFound, format!("no plugin {plugin_id}"));
        };
        let plugin_name = plugin.name.clone();

        let free_req = |plugin: &mut LoadedPlugin| {
            if req_ptr > 0
                && req_len > 0
                && let Some(dealloc) = plugin.dealloc
            {
                let _ = dealloc.call(&mut plugin.store, (req_ptr, req_len));
            }
        };

        match result {
            Ok(TypedResumableCall::Finished(packed)) => {
                free_req(plugin);
                let raw = match read_guest_packed(
                    &mut plugin.store,
                    plugin.memory,
                    plugin.dealloc,
                    packed,
                ) {
                    Ok(b) => b,
                    Err(e) => {
                        return CallResult {
                            call: existing_call_id,
                            ..failed(Status::Error, format!("{plugin_name}: {e}"))
                        };
                    }
                };
                let resp: CallResponse = match serde_json::from_slice(&raw) {
                    Ok(r) => r,
                    Err(e) => {
                        return CallResult {
                            call: existing_call_id,
                            ..failed(
                                Status::Error,
                                format!("{plugin_name}: invalid response JSON: {e}"),
                            )
                        };
                    }
                };
                if !resp.ok {
                    return CallResult {
                        status: Status::Error,
                        value: Variant::Null,
                        error: if resp.error.is_empty() {
                            format!("{plugin_name}: plugin returned error")
                        } else {
                            resp.error
                        },
                        call: existing_call_id,
                    };
                }
                let mut value = match json_to_variant(&resp.value) {
                    Ok(v) => v,
                    Err(e) => {
                        return CallResult {
                            call: existing_call_id,
                            ..failed(Status::Error, format!("{plugin_name}: {e}"))
                        };
                    }
                };
                if expect_view_tree {
                    if matches!(value, Variant::List(_)) {
                        value = vmap([("type", vtext("column")), ("children", value)]);
                    } else if !value.get("type").is_text() {
                        return CallResult {
                            status: Status::Error,
                            value: Variant::Null,
                            error: format!(
                                "{plugin_name}: the view \"{view_name}\" returned a value that is no brulion.ui node"
                            ),
                            call: existing_call_id,
                        };
                    }
                }
                CallResult {
                    status: Status::Ok,
                    value,
                    error: String::new(),
                    call: existing_call_id,
                }
            }
            Ok(TypedResumableCall::HostTrap(handle)) => {
                let pending = plugin.store.data_mut().pending_suspend.take();
                if let Some((kind, question)) = pending {
                    let call_id = if existing_call_id != 0 {
                        existing_call_id
                    } else {
                        self.next_call += 1;
                        self.next_call
                    };
                    self.waiting.insert(
                        call_id,
                        WaitingCall {
                            plugin_id: plugin_id.to_string(),
                            kind,
                            expect_view_tree,
                            view_name: view_name.to_string(),
                            req_ptr,
                            req_len,
                            handle,
                        },
                    );
                    CallResult {
                        status: Status::Suspended,
                        value: question,
                        error: String::new(),
                        call: call_id,
                    }
                } else {
                    free_req(plugin);
                    let err_msg = handle.host_error().to_string();
                    CallResult {
                        call: existing_call_id,
                        ..failed(Status::Error, format!("{plugin_name}: {err_msg}"))
                    }
                }
            }
            Ok(TypedResumableCall::OutOfFuel(_)) => {
                // OutOfFuel abandons the guest stack without unwinding Rust RefCell guards;
                // mark the store poisoned so the next call transparently gets a fresh instance.
                plugin.poisoned = true;
                CallResult {
                    status: Status::Timeout,
                    value: Variant::Null,
                    error: TIMEOUT.into(),
                    call: existing_call_id,
                }
            }
            Err(e) => {
                plugin.poisoned = true;
                let mut r = map_wasmi_error(&plugin_name, &e);
                r.call = existing_call_id;
                r
            }
        }
    }
}

fn map_wasmi_error(plugin_name: &str, err: &WasmiError) -> CallResult {
    if let Some(code) = err.as_trap_code() {
        return match code {
            wasmi::TrapCode::OutOfFuel => failed(Status::Timeout, TIMEOUT),
            wasmi::TrapCode::StackOverflow => failed(
                Status::StackOverflow,
                format!("{plugin_name}: stack overflow"),
            ),
            wasmi::TrapCode::MemoryOutOfBounds => failed(
                Status::Error,
                format!("{plugin_name}: memory out of bounds"),
            ),
            other => failed(Status::Error, format!("{plugin_name}: trap: {other:?}")),
        };
    }
    let msg = err.to_string();
    let lower = msg.to_ascii_lowercase();
    if lower.contains("memory")
        && (lower.contains("limit") || lower.contains("grow") || lower.contains("alloc"))
    {
        return failed(Status::OutOfMemory, NO_MEMORY);
    }
    if lower.contains("fuel") {
        return failed(Status::Timeout, TIMEOUT);
    }
    failed(Status::Error, format!("{plugin_name}: {msg}"))
}

fn write_guest_bytes(
    store: &mut Store<PluginStoreData>,
    memory: Memory,
    alloc: TypedFunc<i32, i32>,
    bytes: &[u8],
) -> Result<i32, String> {
    if bytes.is_empty() {
        return Ok(0);
    }
    let len = i32::try_from(bytes.len()).map_err(|_| "payload too large".to_string())?;
    let ptr = alloc
        .call(&mut *store, len)
        .map_err(|e| format!("guest alloc failed: {e}"))?;
    if ptr <= 0 {
        return Err("guest alloc returned null".into());
    }
    memory
        .write(&mut *store, ptr as usize, bytes)
        .map_err(|e| format!("memory write failed: {e}"))?;
    Ok(ptr)
}

fn read_guest_packed(
    store: &mut Store<PluginStoreData>,
    memory: Memory,
    dealloc: Option<TypedFunc<(i32, i32), ()>>,
    packed: i64,
) -> Result<Vec<u8>, String> {
    let (ptr, len) = unpack_u32_pair(packed);
    if len == 0 {
        return Ok(Vec::new());
    }
    if (len as usize) > MAX_IPC_BYTES {
        return Err(format!("guest response exceeds {MAX_IPC_BYTES} bytes"));
    }
    let mut buf = vec![0u8; len as usize];
    memory
        .read(&*store, ptr as usize, &mut buf)
        .map_err(|e| format!("memory read failed: {e}"))?;
    if let Some(dealloc) = dealloc
        && ptr != 0
    {
        let _ = dealloc.call(&mut *store, (ptr as i32, len as i32));
    }
    Ok(buf)
}

fn define_host_imports(linker: &mut Linker<PluginStoreData>) -> Result<(), WasmiError> {
    linker.func_wrap(
        HOST_MODULE,
        HOST_CALL_FN,
        |mut caller: Caller<'_, PluginStoreData>,
         op_ptr: i32,
         op_len: i32,
         args_ptr: i32,
         args_len: i32|
         -> Result<i64, WasmiError> {
            let Some(memory) = caller
                .get_export(EXPORT_MEMORY)
                .and_then(|e| e.into_memory())
            else {
                return Ok(store_err(caller.data_mut(), "missing memory export"));
            };
            if op_ptr < 0 || op_len < 0 || args_ptr < 0 || args_len < 0 {
                return Ok(store_err(caller.data_mut(), "negative pointer or length"));
            }
            if (op_len as usize) > 128 || (args_len as usize) > MAX_IPC_BYTES {
                return Ok(store_err(caller.data_mut(), "host_call argument too large"));
            }
            let mut op_bytes = vec![0u8; op_len as usize];
            if memory
                .read(&caller, op_ptr as usize, &mut op_bytes)
                .is_err()
            {
                return Ok(store_err(caller.data_mut(), "invalid op slice"));
            }
            let Ok(op) = std::str::from_utf8(&op_bytes) else {
                return Ok(store_err(caller.data_mut(), "op is not valid UTF-8"));
            };
            let mut args_bytes = vec![0u8; args_len as usize];
            if args_len > 0
                && memory
                    .read(&caller, args_ptr as usize, &mut args_bytes)
                    .is_err()
            {
                return Ok(store_err(caller.data_mut(), "invalid args slice"));
            }
            let args_json: JsonValue = if args_bytes.is_empty() {
                JsonValue::Object(serde_json::Map::new())
            } else {
                match serde_json::from_slice(&args_bytes) {
                    Ok(v) => v,
                    Err(e) => {
                        return Ok(store_err(
                            caller.data_mut(),
                            &format!("invalid args JSON: {e}"),
                        ));
                    }
                }
            };

            let data = caller.data_mut();
            let shared = data.shared.clone();
            let mut data_cache = shared.data_cache.borrow_mut();
            let mut reads = shared.reads.borrow_mut();
            let mut app = shared.app.borrow_mut();
            let outcome = {
                let mut dctx = DispatchCtx {
                    plugin_id: &data.plugin_id,
                    permissions: &data.permissions,
                    data: &data.data,
                    data_cache: &mut data_cache,
                    settings_decl: &data.settings_decl,
                    host: &shared.host,
                    no_writes: data.no_writes,
                    loading: data.loading,
                    reads: &mut reads,
                    app: &mut app,
                    known_views: &data.known_views,
                };
                dispatch_host_call(&mut dctx, op, &args_json)
            };
            drop(app);
            drop(reads);
            drop(data_cache);

            match outcome {
                HostOutcome::Ok(val) => {
                    let encoded = serde_json::to_vec(&val).unwrap_or_else(|_| b"null".to_vec());
                    let len = encoded.len() as u32;
                    data.response_buf = encoded;
                    Ok(pack_u32_pair(HOST_STATUS_OK, len))
                }
                HostOutcome::Err(msg) => Ok(store_err(data, &msg)),
                HostOutcome::Suspend { kind, question } => {
                    data.pending_suspend = Some((kind.clone(), question));
                    Err(WasmiError::host(SuspendTrap { kind }))
                }
            }
        },
    )?;

    linker.func_wrap(
        HOST_MODULE,
        HOST_READ_RESULT_FN,
        |mut caller: Caller<'_, PluginStoreData>, dst_ptr: i32, dst_len: i32| -> i32 {
            if dst_ptr < 0 || dst_len <= 0 {
                return 0;
            }
            let Some(memory) = caller
                .get_export(EXPORT_MEMORY)
                .and_then(|e| e.into_memory())
            else {
                return 0;
            };
            let bytes = caller.data().response_buf.clone();
            let n = bytes.len().min(dst_len as usize);
            if n == 0 {
                return 0;
            }
            if memory
                .write(&mut caller, dst_ptr as usize, &bytes[..n])
                .is_err()
            {
                return 0;
            }
            n as i32
        },
    )?;

    Ok(())
}

fn store_err(data: &mut PluginStoreData, msg: &str) -> i64 {
    let bytes = msg.as_bytes().to_vec();
    let len = bytes.len() as u32;
    data.response_buf = bytes;
    pack_u32_pair(HOST_STATUS_ERR, len)
}
