//! Sandboxed WebAssembly plugin engine over [`wasmi`].
//!
//! Each loaded WASM plugin runs inside its own [`wasmi::Store`] with:
//! - isolated linear memory bounded by [`StoreLimitsBuilder`] (default 64 MiB),
//! - unbypassable instruction budget via [`wasmi`] fuel metering (maps to [`Status::Timeout`]),
//! - zero WASI imports (only `brulion.host_call` and `brulion.host_read_result`),
//! - resumable calls (`TypedResumableCall`) for suspending operations (`ask`, `choose`, `form`, `ai`).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

use brulion_extensions::appapi::{Contribution, InputRule, TagStyle, ViewReplacement};
use brulion_extensions::{
    CallResult, CommandInfo, DataValue, HookInfo, Host, MacroInfo, Reads, Status, ThemeInfo,
    VariableInfo, Variant, VariantExt, VariantMap, ViewInfo, vmap, vtext,
};
use serde_json::Value as JsonValue;
use wasmi::errors::{HostError, LimiterError, MemoryError, TableError};
use wasmi::{
    Caller, Config, Engine as WasmiEngine, Error as WasmiError, Instance, Linker, Memory, Module,
    ResourceLimiter, Store, StoreLimits, StoreLimitsBuilder, TypedFunc, TypedResumableCall,
    TypedResumableCallHostTrap, Val,
};

use crate::abi::{
    ABI_VERSION_V1, ABI_VERSION_V2, CallRequest, CallResponse, DEFAULT_MIDDLEWARE_FUEL,
    DEFAULT_SEAM_FUEL, EXPORT_ABI_VERSION, EXPORT_ALLOC, EXPORT_CALL, EXPORT_DEALLOC,
    EXPORT_DISPOSE, EXPORT_MANIFEST, EXPORT_MEMORY, HOST_CALL_FN, HOST_MODULE, HOST_READ_RESULT_FN,
    HOST_STATUS_ERR, HOST_STATUS_OK, MAX_IPC_BYTES, MAX_MANIFEST_BYTES, ManifestSeam,
    ManifestToolset, PluginDocReadResult, PluginDocSummary, PluginEffect, PluginEffectKind,
    PluginManifest, RuntimeInspectSnapshot, RuntimePluginInspect, extract_markdown_outline,
    extract_markdown_section, json_to_variant, pack_u32_pair, unpack_u32_pair,
    validate_dependency_graph, validate_manifest_v2, variant_map_to_json, variant_to_json,
};
use crate::host_dispatch::{
    AppDecorator, AppState, DispatchCtx, HostOutcome, PluginAppSnapshot, dispatch_host_call,
    effective_settings,
};
use crate::middleware::MiddlewareParticipant;
use crate::seams::ToolCallInput;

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
    /// True for session-only plugins loaded via `app load --wasm` (never persisted as vault notes).
    pub ephemeral: bool,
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

    #[must_use]
    pub fn ephemeral(mut self, ephemeral: bool) -> Self {
        self.ephemeral = ephemeral;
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

/// Sentinel host error returned when a plugin attempts to suspend (`ask`/`choose`/`form`/`ai`)
/// during a non-interactive tool, seam, or middleware call.
#[derive(Debug, Clone)]
struct SuspendForbiddenTrap {
    kind: String,
}

impl fmt::Display for SuspendForbiddenTrap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "suspend `{}` is forbidden during tool, seam, or middleware execution",
            self.kind
        )
    }
}

impl HostError for SuspendForbiddenTrap {}

/// Shared engine state reachable from host callbacks across all loaded plugin stores.
struct EngineShared {
    host: Rc<RefCell<dyn Host>>,
    data_cache: RefCell<HashMap<String, Variant>>,
    reads: RefCell<Option<Reads>>,
    app: RefCell<AppState>,
}

/// Wraps [`StoreLimits`] so denied linear-memory growth can be classified as
/// [`Status::OutOfMemory`] even when a guest allocator converts `memory.grow == -1` into a null
/// return or an `unreachable` abort trap.
struct TrackedLimits {
    inner: StoreLimits,
    memory_limit_hit: bool,
}

impl TrackedLimits {
    fn new(limits: WasmLimits) -> Self {
        let inner = StoreLimitsBuilder::new()
            .memory_size(limits.memory_bytes)
            .table_elements(limits.table_elements)
            .instances(16)
            .memories(4)
            .tables(16)
            .build();
        Self {
            inner,
            memory_limit_hit: false,
        }
    }
}

impl ResourceLimiter for TrackedLimits {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> Result<bool, LimiterError> {
        match self.inner.memory_growing(current, desired, maximum) {
            Ok(true) => Ok(true),
            Ok(false) => {
                self.memory_limit_hit = true;
                Ok(false)
            }
            Err(e) => {
                self.memory_limit_hit = true;
                Err(e)
            }
        }
    }

    fn memory_grow_failed(&mut self, error: &MemoryError) -> Result<(), LimiterError> {
        self.memory_limit_hit = true;
        self.inner.memory_grow_failed(error)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> Result<bool, LimiterError> {
        self.inner.table_growing(current, desired, maximum)
    }

    fn table_grow_failed(&mut self, error: &TableError) -> Result<(), LimiterError> {
        self.inner.table_grow_failed(error)
    }

    fn instances(&self) -> usize {
        self.inner.instances()
    }

    fn tables(&self) -> usize {
        self.inner.tables()
    }

    fn memories(&self) -> usize {
        self.inner.memories()
    }
}

/// Per-plugin store data owned by each `wasmi::Store`.
struct PluginStoreData {
    plugin_id: String,
    permissions: Vec<String>,
    data: BTreeMap<String, DataValue>,
    settings_decl: Vec<Variant>,
    known_views: Vec<String>,
    shared: Rc<EngineShared>,
    limits: TrackedLimits,
    response_buf: Vec<u8>,
    pending_suspend: Option<(String, Variant)>,
    no_writes: bool,
    disallow_suspend: bool,
    loading: bool,
    /// Staging app-state used during `instantiate_plugin` so a failed reload never corrupts live state.
    staged_app: Option<AppState>,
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
    dispose_fn: Option<TypedFunc<(), i32>>,
    generation: u64,
    abi_version: i32,
    ephemeral: bool,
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
    next_generation: u64,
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

    /// Returns the runtime version string (`"wasmi 2.0 (ABI v1/v2)"`).
    pub fn version() -> String {
        format!("wasmi 2.0 (ABI v{ABI_VERSION_V1}/v{ABI_VERSION_V2})")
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
            next_generation: 0,
            running: false,
            limits,
        });
        Ok(())
    }

    /// Stops the runtime and drops all loaded plugins.
    pub fn stop(&self) {
        if let Some(rt) = self.runtime.borrow_mut().take() {
            rt.shared.data_cache.borrow_mut().clear();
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

    /// Loads (or atomically hot-swaps) a pre-compiled [`Module`] into its own isolated store.
    ///
    /// On failure (invalid ABI, oversized/invalid manifest, unauthorized `declaredCaps`,
    /// dependency cycle, instantiation or start trap), any previously loaded generation remains
    /// live and untouched with all its registrations intact.
    pub fn load_compiled(&self, plugin: &WasmPlugin, module: Module) -> CallResult {
        let mut guard = self.runtime.borrow_mut();
        let Some(rt) = guard.as_mut() else {
            return failed(Status::Error, NOT_STARTED);
        };
        if rt.running {
            return failed(Status::Error, BUSY);
        }

        let name = if plugin.name.is_empty() {
            plugin.id.clone()
        } else {
            plugin.name.clone()
        };

        let next_gen = rt.next_generation.saturating_add(1);
        let (loaded, staged_snap) = match rt.instantiate_plugin(
            &plugin.id,
            name,
            plugin.permissions.clone(),
            plugin.data.clone(),
            module,
            plugin.ephemeral,
            next_gen,
        ) {
            Ok(pair) => pair,
            Err(err_result) => return err_result,
        };

        // Atomic commit: dispose old generation (best-effort), cancel stale timer, swap app state.
        let had_old = rt.plugins.contains_key(&plugin.id);
        if let Some(mut old) = rt.plugins.remove(&plugin.id) {
            run_dispose_best_effort(&mut old, rt.limits.fuel);
        }
        if had_old {
            rt.waiting.retain(|_, w| w.plugin_id != plugin.id);
            let prefix = format!("{}/", plugin.id);
            rt.shared
                .data_cache
                .borrow_mut()
                .retain(|k, _| !k.starts_with(&prefix));
            rt.shared.host.borrow_mut().stop_timer(&plugin.id);
        }
        let app_changed = rt
            .shared
            .app
            .borrow_mut()
            .replace_plugin_from(&plugin.id, staged_snap);
        if app_changed {
            rt.shared.host.borrow_mut().app_changed(&plugin.id);
        }
        rt.next_generation = next_gen;
        rt.plugins.insert(plugin.id.clone(), loaded);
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

    pub fn decorators(&self, slot: &str) -> Vec<AppDecorator> {
        self.runtime
            .borrow()
            .as_ref()
            .map(|rt| rt.shared.app.borrow().decorators_in(slot))
            .unwrap_or_default()
    }

    pub fn generation_of(&self, id: &str) -> Option<u64> {
        self.runtime
            .borrow()
            .as_ref()
            .and_then(|rt| rt.plugins.get(id).map(|p| p.generation))
    }

    pub fn abi_version_of(&self, id: &str) -> Option<i32> {
        self.runtime
            .borrow()
            .as_ref()
            .and_then(|rt| rt.plugins.get(id).map(|p| p.abi_version))
    }

    pub fn app_revision(&self) -> i64 {
        self.app_revision_base.get()
            + self
                .runtime
                .borrow()
                .as_ref()
                .map_or(0, |rt| rt.shared.app.borrow().revision)
    }

    /// Returns a live inspection snapshot of every loaded plugin, its generation, effects,
    /// dependencies, toolsets, seams, and documentation topics.
    pub fn inspect_runtime(&self) -> RuntimeInspectSnapshot {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return RuntimeInspectSnapshot {
                runtime: Self::version(),
                abi_supported: vec![ABI_VERSION_V1, ABI_VERSION_V2],
                plugins: Vec::new(),
            };
        };

        let mut dep_graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (id, p) in &rt.plugins {
            dep_graph.insert(id.clone(), p.manifest.requires.clone());
        }
        let missing_map = validate_dependency_graph(&dep_graph).unwrap_or_default();
        let app = rt.shared.app.borrow();
        let mut plugins = Vec::with_capacity(rt.plugins.len());
        for (id, p) in &rt.plugins {
            let mut effects = collect_manifest_effects(id, p.generation, &p.manifest);
            effects.extend(app.effects_for(id, p.generation));
            let missing_requires = missing_map.get(id).cloned().unwrap_or_default();
            let status = if p.poisoned {
                "poisoned"
            } else if !missing_requires.is_empty() {
                "missing_dependency"
            } else {
                "active"
            };
            plugins.push(RuntimePluginInspect {
                id: id.clone(),
                name: p.name.clone(),
                version: p.manifest.version.clone(),
                generation: p.generation,
                abi_version: p.abi_version,
                ephemeral: p.ephemeral,
                source_lang: p.manifest.source_lang.clone(),
                declared_caps: p.manifest.declared_caps.clone(),
                permissions: p.permissions.clone(),
                requires: p.manifest.requires.clone(),
                missing_requires,
                status: status.to_string(),
                error: None,
                effects,
                docs_topics: p
                    .manifest
                    .docs
                    .as_ref()
                    .map(|d| d.topics.clone())
                    .unwrap_or_default(),
                toolset_ids: p.manifest.toolsets.iter().map(|t| t.id.clone()).collect(),
                seam_keys: p
                    .manifest
                    .seams
                    .iter()
                    .map(|s| format!("{}:{}", s.seam, s.key))
                    .collect(),
                middleware: p.manifest.middleware.clone(),
            });
        }
        RuntimeInspectSnapshot {
            runtime: Self::version(),
            abi_supported: vec![ABI_VERSION_V1, ABI_VERSION_V2],
            plugins,
        }
    }

    /// Lists documentation summaries declared by loaded plugins without calling guest code.
    pub fn list_docs(&self) -> Vec<PluginDocSummary> {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return Vec::new();
        };
        rt.plugins
            .iter()
            .map(|(id, p)| {
                let (has_readme, topics) = match &p.manifest.docs {
                    Some(d) => (
                        !d.readme.is_empty() || !d.readme_markdown.is_empty(),
                        d.topics.clone(),
                    ),
                    None => (false, Vec::new()),
                };
                PluginDocSummary {
                    id: id.clone(),
                    name: p.name.clone(),
                    description: p.manifest.description.clone(),
                    has_readme,
                    topics,
                }
            })
            .collect()
    }

    /// Reads plugin documentation (full text, heading outline, or one section) directly from
    /// the cached manifest without invoking guest code.
    pub fn read_doc(
        &self,
        id: &str,
        topic: Option<&str>,
        outline_only: bool,
        section: Option<&str>,
    ) -> Result<PluginDocReadResult, String> {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return Err(NOT_STARTED.to_string());
        };
        let Some(p) = rt.plugins.get(id) else {
            return Err(format!("plugin `{id}` is not loaded"));
        };
        let topic_key = topic
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("README");
        if topic_key.contains("..") || topic_key.contains('/') || topic_key.contains('\\') {
            return Err(format!("invalid doc topic `{topic_key}`"));
        }
        let markdown =
            match &p.manifest.docs {
                Some(d) if topic_key.eq_ignore_ascii_case("README") => {
                    if !d.readme_markdown.is_empty() {
                        d.readme_markdown.clone()
                    } else if !d.readme.is_empty() {
                        d.readme.clone()
                    } else {
                        format!("# {}\n\n{}\n", p.name, p.manifest.description)
                    }
                }
                Some(d) => d.topic_markdown.get(topic_key).cloned().ok_or_else(|| {
                    format!("plugin `{id}` has no embedded doc topic `{topic_key}`")
                })?,
                None if topic_key.eq_ignore_ascii_case("README") => {
                    format!("# {}\n\n{}\n", p.name, p.manifest.description)
                }
                None => return Err(format!("plugin `{id}` declares no doc topic `{topic_key}`")),
            };
        let outline = extract_markdown_outline(&markdown);
        let content = if outline_only {
            String::new()
        } else if let Some(sec) = section.map(str::trim).filter(|s| !s.is_empty()) {
            extract_markdown_section(&markdown, sec)
                .ok_or_else(|| format!("doc section `{sec}` not found in `{id}:{topic_key}`"))?
        } else {
            markdown
        };
        Ok(PluginDocReadResult {
            id: id.to_string(),
            topic: topic_key.to_string(),
            title: p.name.clone(),
            content,
            outline,
        })
    }

    // ---- Stage 4 discovery helpers ------------------------------------------------------------

    /// Returns all loaded plugins that declare middleware for `stage`.
    pub fn middleware_participants(&self, stage: &str) -> Vec<MiddlewareParticipant> {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (id, p) in &rt.plugins {
            if p.manifest.middleware.iter().any(|m| m == stage) {
                out.push(MiddlewareParticipant {
                    plugin_id: id.clone(),
                    generation: p.generation,
                    priority: p.manifest.middleware_priority,
                });
            }
        }
        out
    }

    /// Returns all `(plugin_id, generation, ManifestSeam)` providers registered for `seam`
    /// (or all seams when `seam` is empty).
    pub fn seam_providers(&self, seam: &str) -> Vec<(String, u64, ManifestSeam)> {
        let guard = self.runtime.borrow();
        let Some(rt) = guard.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (id, p) in &rt.plugins {
            for s in &p.manifest.seams {
                if seam.is_empty() || s.seam == seam {
                    out.push((id.clone(), p.generation, s.clone()));
                }
            }
        }
        out
    }

    /// Returns declared toolsets of loaded plugin `id`.
    pub fn toolsets_of(&self, id: &str) -> Vec<ManifestToolset> {
        self.runtime
            .borrow()
            .as_ref()
            .and_then(|rt| rt.plugins.get(id).map(|p| p.manifest.toolsets.clone()))
            .unwrap_or_default()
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
            false,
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
            true,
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
            true,
            Some(fuel.unwrap_or(DEFAULT_MACRO_FUEL)),
        )
    }

    /// Invokes a declared agent tool (`kind: "tool"`, `action: toolset_id`, `name: tool_name`).
    ///
    /// Enforces:
    /// - toolset & tool presence in `manifest.toolsets`
    /// - `no_writes = !tool.mutates || input.scope.read_only || !has_permission("write")`
    /// - suspends (`ask`/`choose`/`form`/`ai`) strictly forbidden.
    pub fn run_tool(
        &self,
        plugin_id: &str,
        toolset_id: &str,
        tool_name: &str,
        input: &ToolCallInput,
    ) -> CallResult {
        let no_writes = {
            let guard = self.runtime.borrow();
            let Some(rt) = guard.as_ref() else {
                return failed(Status::Error, NOT_STARTED);
            };
            let Some(plugin) = rt.plugins.get(plugin_id) else {
                return failed(Status::NotFound, format!("no plugin {plugin_id}"));
            };
            let Some(tool) = plugin
                .manifest
                .toolsets
                .iter()
                .find(|ts| ts.id == toolset_id)
                .and_then(|ts| ts.tools.iter().find(|t| t.name == tool_name))
            else {
                return failed(
                    Status::NotFound,
                    format!("no tool {plugin_id}/{toolset_id}:{tool_name}"),
                );
            };
            let has_write = plugin.permissions.iter().any(|p| p == "write");
            !tool.mutates || input.scope.read_only || !has_write
        };

        let params = match serde_json::to_value(input) {
            Ok(v) => v,
            Err(e) => return failed(Status::Error, format!("serialization failed: {e}")),
        };
        self.invoke(
            plugin_id,
            CallRequest {
                kind: "tool".into(),
                name: tool_name.into(),
                action: toolset_id.into(),
                params,
            },
            no_writes,
            false,
            true,
            None,
        )
    }

    /// Invokes a declared capability seam (`kind: "seam"`, `action: seam`, `name: key`).
    ///
    /// Always runs with `no_writes = true` (pure in-memory transform; host performs all vault
    /// writes through the vault jail), suspends forbidden, and `DEFAULT_SEAM_FUEL`.
    pub fn run_seam(
        &self,
        plugin_id: &str,
        seam: &str,
        key: &str,
        params: JsonValue,
        fuel: Option<u64>,
    ) -> CallResult {
        self.invoke(
            plugin_id,
            CallRequest {
                kind: "seam".into(),
                name: key.into(),
                action: seam.into(),
                params,
            },
            true,
            false,
            true,
            Some(fuel.unwrap_or(DEFAULT_SEAM_FUEL)),
        )
    }

    /// Invokes a declared waterfall middleware stage (`kind: "middleware"`, `name: stage`).
    ///
    /// Always runs with `no_writes = true`, suspends forbidden, and `DEFAULT_MIDDLEWARE_FUEL`.
    pub fn run_middleware(
        &self,
        plugin_id: &str,
        stage: &str,
        params: JsonValue,
        fuel: Option<u64>,
    ) -> CallResult {
        self.invoke(
            plugin_id,
            CallRequest {
                kind: "middleware".into(),
                name: stage.into(),
                action: String::new(),
                params,
            },
            true,
            false,
            true,
            Some(fuel.unwrap_or(DEFAULT_MIDDLEWARE_FUEL)),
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

    /// The plugins in a call that waits for an answer: no other call can enter them.
    pub fn waiting_plugins(&self) -> HashSet<String> {
        self.runtime
            .borrow()
            .as_ref()
            .map(|rt| rt.waiting.values().map(|w| w.plugin_id.clone()).collect())
            .unwrap_or_default()
    }

    /// Gives up the call `call` that waits for an answer.
    pub fn cancel_call(&self, call: i64) {
        if let Some(rt) = self.runtime.borrow_mut().as_mut() {
            rt.give_up(call);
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
                rt.give_up(id);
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
        plugin.store.data_mut().limits.memory_limit_hit = false;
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
        disallow_suspend: bool,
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
            && let Err(err_result) = rt.reinstantiate(plugin_id)
        {
            return err_result;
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
            "tool" => plugin
                .manifest
                .toolsets
                .iter()
                .find(|ts| ts.id == req.action)
                .is_some_and(|ts| ts.tools.iter().any(|t| t.name == req.name)),
            "seam" => plugin
                .manifest
                .seams
                .iter()
                .any(|s| s.seam == req.action && s.key == req.name),
            "middleware" => plugin.manifest.middleware.iter().any(|m| m == &req.name),
            _ => false,
        };
        if !found {
            let what = match req.kind.as_str() {
                "action" => format!("no action {} in view {plugin_id}/{}", req.action, req.name),
                "tool" => format!("no tool {plugin_id}/{}:{}", req.action, req.name),
                "seam" => format!("no seam {plugin_id}/{}:{}", req.action, req.name),
                _ => format!("no {} {plugin_id}/{}", req.kind, req.name),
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
        plugin.store.data_mut().disallow_suspend = disallow_suspend;
        plugin.store.data_mut().pending_suspend = None;
        plugin.store.data_mut().response_buf.clear();
        plugin.store.data_mut().limits.memory_limit_hit = false;

        rt.running = true;
        let ptr = match write_guest_bytes(
            &plugin.name,
            &mut plugin.store,
            plugin.memory,
            plugin.alloc,
            &req_bytes,
        ) {
            Ok(p) => p,
            Err(err_result) => {
                plugin.poisoned = true;
                plugin.store.data_mut().no_writes = false;
                plugin.store.data_mut().disallow_suspend = false;
                rt.running = false;
                return err_result;
            }
        };

        let req_len = req_bytes.len() as i32;
        let call_res = plugin
            .call_fn
            .call_resumable(&mut plugin.store, (ptr, req_len));
        plugin.store.data_mut().no_writes = false;
        plugin.store.data_mut().disallow_suspend = false;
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

impl Drop for WasmEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

impl ActiveRuntime {
    /// Drops the waiting call `call`. The guest's stack is left where it stopped, with what it
    /// had borrowed there: the plugin's next call gets a fresh instance.
    fn give_up(&mut self, call: i64) {
        if let Some(waiting) = self.waiting.remove(&call)
            && let Some(plugin) = self.plugins.get_mut(&waiting.plugin_id)
        {
            plugin.poisoned = true;
        }
    }

    fn drop_plugin(&mut self, id: &str) {
        self.waiting.retain(|_, w| w.plugin_id != id);
        if let Some(mut old) = self.plugins.remove(id) {
            run_dispose_best_effort(&mut old, self.limits.fuel);
        }
        let prefix = format!("{id}/");
        self.shared
            .data_cache
            .borrow_mut()
            .retain(|k, _| !k.starts_with(&prefix));
        self.shared.host.borrow_mut().stop_timer(id);
        let changed = self.shared.app.borrow_mut().drop_plugin(id);
        if changed {
            self.shared.host.borrow_mut().app_changed(id);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn instantiate_plugin(
        &mut self,
        id: &str,
        name: String,
        permissions: Vec<String>,
        data: BTreeMap<String, DataValue>,
        module: Module,
        ephemeral: bool,
        generation: u64,
    ) -> Result<(LoadedPlugin, PluginAppSnapshot), CallResult> {
        let store_data = PluginStoreData {
            plugin_id: id.to_string(),
            permissions: permissions.clone(),
            data: data.clone(),
            settings_decl: Vec::new(),
            known_views: Vec::new(),
            shared: self.shared.clone(),
            limits: TrackedLimits::new(self.limits),
            response_buf: Vec::new(),
            pending_suspend: None,
            no_writes: false,
            disallow_suspend: false,
            loading: true,
            staged_app: Some(AppState::default()),
        };

        let mut store = Store::new(&self.wasmi_engine, store_data);
        store.limiter(|d| &mut d.limits);
        if let Err(e) = store.set_fuel(self.limits.fuel) {
            return Err(failed(Status::Error, format!("fuel setup failed: {e}")));
        }

        let mut linker = <Linker<PluginStoreData>>::new(&self.wasmi_engine);
        if let Err(e) = define_host_imports(&mut linker) {
            return Err(failed(Status::Error, format!("host linker error: {e}")));
        }

        self.running = true;
        let instance: Instance = match linker.instantiate_and_start(&mut store, &module) {
            Ok(inst) => inst,
            Err(e) => {
                self.running = false;
                let mem_hit = store.data().limits.memory_limit_hit;
                return Err(map_wasmi_error(&name, &e, mem_hit));
            }
        };

        let Some(memory) = instance.get_memory(&store, EXPORT_MEMORY) else {
            self.running = false;
            return Err(failed(
                Status::Error,
                format!("{name}: WASM plugin must export `{EXPORT_MEMORY}`"),
            ));
        };
        let alloc = match instance.get_typed_func::<i32, i32>(&store, EXPORT_ALLOC) {
            Ok(f) => f,
            Err(e) => {
                self.running = false;
                return Err(failed(
                    Status::Error,
                    format!("{name}: missing `{EXPORT_ALLOC}` export: {e}"),
                ));
            }
        };
        let dealloc = instance
            .get_typed_func::<(i32, i32), ()>(&store, EXPORT_DEALLOC)
            .ok();
        let manifest_fn = match instance.get_typed_func::<(), i64>(&store, EXPORT_MANIFEST) {
            Ok(f) => f,
            Err(e) => {
                self.running = false;
                return Err(failed(
                    Status::Error,
                    format!("{name}: missing `{EXPORT_MANIFEST}` export: {e}"),
                ));
            }
        };
        let call_fn = match instance.get_typed_func::<(i32, i32), i64>(&store, EXPORT_CALL) {
            Ok(f) => f,
            Err(e) => {
                self.running = false;
                return Err(failed(
                    Status::Error,
                    format!("{name}: missing `{EXPORT_CALL}` export: {e}"),
                ));
            }
        };
        let dispose_fn = instance
            .get_typed_func::<(), i32>(&store, EXPORT_DISPOSE)
            .ok();

        let mut negotiated_abi = ABI_VERSION_V1;
        if let Ok(abi_fn) = instance.get_typed_func::<(), i32>(&store, EXPORT_ABI_VERSION) {
            match abi_fn.call(&mut store, ()) {
                Ok(ver) if ver == ABI_VERSION_V1 || ver == ABI_VERSION_V2 => {
                    negotiated_abi = ver;
                }
                Ok(ver) => {
                    self.running = false;
                    return Err(failed(
                        Status::Error,
                        format!(
                            "{name}: unsupported WASM plugin ABI version {ver} (expected {ABI_VERSION_V1} or {ABI_VERSION_V2})"
                        ),
                    ));
                }
                Err(e) => {
                    self.running = false;
                    let mem_hit = store.data().limits.memory_limit_hit;
                    return Err(map_wasmi_error(&name, &e, mem_hit));
                }
            }
        }

        // Read manifest (allow read-only host calls and staged app.* registrations while loading).
        let packed = match manifest_fn.call(&mut store, ()) {
            Ok(p) => p,
            Err(e) => {
                self.running = false;
                let mem_hit = store.data().limits.memory_limit_hit;
                return Err(map_wasmi_error(&name, &e, mem_hit));
            }
        };
        store.data_mut().loading = false;
        self.running = false;

        let manifest_bytes = match read_guest_packed(&mut store, memory, dealloc, packed) {
            Ok(b) => b,
            Err(e) => {
                return Err(failed(Status::Error, format!("{name}: {e}")));
            }
        };
        if manifest_bytes.len() > MAX_MANIFEST_BYTES {
            return Err(failed(
                Status::Error,
                format!(
                    "{name}: manifest JSON exceeds {MAX_MANIFEST_BYTES} bytes ({} bytes)",
                    manifest_bytes.len()
                ),
            ));
        }
        let manifest: PluginManifest = match serde_json::from_slice(&manifest_bytes) {
            Ok(m) => m,
            Err(e) => {
                return Err(failed(
                    Status::Error,
                    format!("{name}: invalid manifest JSON: {e}"),
                ));
            }
        };
        if let Err(err) = validate_manifest_v2(id, &manifest, &permissions) {
            return Err(failed(Status::Error, format!("{name}: {err}")));
        }
        if let Some(m_abi) = manifest.abi_version
            && m_abi != negotiated_abi
        {
            return Err(failed(
                Status::Error,
                format!(
                    "{name}: manifest abiVersion {m_abi} does not match brulion_abi_version() {negotiated_abi}"
                ),
            ));
        }

        // Check dependency cycles across already-loaded plugins + candidate before committing.
        let mut dep_graph: BTreeMap<String, Vec<String>> = self
            .plugins
            .iter()
            .filter(|(pid, _)| pid.as_str() != id)
            .map(|(pid, p)| (pid.clone(), p.manifest.requires.clone()))
            .collect();
        dep_graph.insert(id.to_string(), manifest.requires.clone());
        if let Err(err) = validate_dependency_graph(&dep_graph) {
            return Err(failed(Status::Error, format!("{name}: {err}")));
        }

        let mut settings_decl = Vec::new();
        for s in &manifest.settings {
            if let Ok(v) = json_to_variant(s) {
                settings_decl.push(v);
            }
        }
        let known_views: Vec<String> = manifest.views.iter().map(|v| v.name.clone()).collect();

        // Apply declarative ABI v2 manifest app registrations into the staged AppState.
        let mut staged_app = store.data_mut().staged_app.take().unwrap_or_default();
        if let Err(err) = apply_manifest_app_declarations(
            id,
            &permissions,
            &data,
            &settings_decl,
            &known_views,
            &self.shared.host,
            &mut staged_app,
            &manifest,
        ) {
            return Err(failed(Status::Error, format!("{name}: {err}")));
        }

        // Prune any `replaceView` or `decorate` declared during `brulion_manifest()` that points
        // to a view the manifest did not actually expose.
        staged_app
            .view_replacements
            .retain(|r| r.extension != id || known_views.iter().any(|v| v == &r.view));
        staged_app
            .decorators
            .retain(|d| d.extension != id || known_views.iter().any(|v| v == &d.view));

        let staged_snap = staged_app.snapshot_plugin(id);
        store.data_mut().settings_decl = settings_decl;
        store.data_mut().known_views = known_views;

        Ok((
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
                dispose_fn,
                generation,
                abi_version: negotiated_abi,
                ephemeral,
                poisoned: false,
            },
            staged_snap,
        ))
    }

    /// Reinstantiates a poisoned plugin store from its already-compiled [`wasmi::Module`] and
    /// re-runs `brulion_manifest()` so a previous trap or `OutOfFuel` never leaves guest state
    /// wedged or manifest invariants stale.
    fn reinstantiate(&mut self, id: &str) -> Result<(), CallResult> {
        let Some(old) = self.plugins.get(id) else {
            return Err(failed(Status::NotFound, format!("no plugin {id}")));
        };
        let module = old.module.clone();
        let name = old.name.clone();
        let permissions = old.permissions.clone();
        let data = old.data.clone();
        let ephemeral = old.ephemeral;
        let next_gen = self.next_generation.saturating_add(1);

        let (loaded, staged_snap) =
            self.instantiate_plugin(id, name, permissions, data, module, ephemeral, next_gen)?;
        if let Some(mut old_plugin) = self.plugins.remove(id) {
            run_dispose_best_effort(&mut old_plugin, self.limits.fuel);
        }
        self.waiting.retain(|_, w| w.plugin_id != id);
        self.shared.host.borrow_mut().stop_timer(id);
        let app_changed = self
            .shared
            .app
            .borrow_mut()
            .replace_plugin_from(id, staged_snap);
        if app_changed {
            self.shared.host.borrow_mut().app_changed(id);
        }
        self.next_generation = next_gen;
        self.plugins.insert(id.to_string(), loaded);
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
                    plugin.poisoned = true;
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
                let mem_hit = plugin.store.data().limits.memory_limit_hit;
                let mut r = map_wasmi_error(&plugin_name, &e, mem_hit);
                r.call = existing_call_id;
                r
            }
        }
    }
}

fn map_wasmi_error(plugin_name: &str, err: &WasmiError, memory_limit_hit: bool) -> CallResult {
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
            wasmi::TrapCode::UnreachableCodeReached if memory_limit_hit => {
                failed(Status::OutOfMemory, NO_MEMORY)
            }
            other => failed(Status::Error, format!("{plugin_name}: trap: {other:?}")),
        };
    }
    let msg = err.to_string();
    let lower = msg.to_ascii_lowercase();
    if memory_limit_hit
        || (lower.contains("memory")
            && (lower.contains("limit") || lower.contains("grow") || lower.contains("alloc")))
    {
        return failed(Status::OutOfMemory, NO_MEMORY);
    }
    if lower.contains("fuel") {
        return failed(Status::Timeout, TIMEOUT);
    }
    failed(Status::Error, format!("{plugin_name}: {msg}"))
}

fn write_guest_bytes(
    plugin_name: &str,
    store: &mut Store<PluginStoreData>,
    memory: Memory,
    alloc: TypedFunc<i32, i32>,
    bytes: &[u8],
) -> Result<i32, CallResult> {
    if bytes.is_empty() {
        return Ok(0);
    }
    let len = i32::try_from(bytes.len())
        .map_err(|_| failed(Status::Error, format!("{plugin_name}: payload too large")))?;
    let ptr = alloc.call(&mut *store, len).map_err(|e| {
        let mem_hit = store.data().limits.memory_limit_hit;
        map_wasmi_error(plugin_name, &e, mem_hit)
    })?;
    if ptr <= 0 {
        return Err(failed(Status::OutOfMemory, NO_MEMORY));
    }
    memory
        .write(&mut *store, ptr as usize, bytes)
        .map_err(|e| {
            failed(
                Status::Error,
                format!("{plugin_name}: memory write failed: {e}"),
            )
        })?;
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
            if data.disallow_suspend && matches!(op, "ask" | "choose" | "form" | "ai") {
                return Err(WasmiError::host(SuspendForbiddenTrap {
                    kind: op.to_string(),
                }));
            }
            let shared = data.shared.clone();
            let mut data_cache = shared.data_cache.borrow_mut();
            let mut reads = shared.reads.borrow_mut();
            let outcome = if let Some(staged) = data.staged_app.as_mut() {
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
                    app: staged,
                    known_views: &data.known_views,
                };
                dispatch_host_call(&mut dctx, op, &args_json)
            } else {
                let mut app = shared.app.borrow_mut();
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
                    if data.disallow_suspend {
                        return Err(WasmiError::host(SuspendForbiddenTrap { kind }));
                    }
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

fn run_dispose_best_effort(plugin: &mut LoadedPlugin, fuel: u64) {
    let Some(dispose_fn) = plugin.dispose_fn else {
        return;
    };
    let budget = fuel.min(50_000_000);
    let _ = plugin.store.set_fuel(budget);
    plugin.store.data_mut().no_writes = true;
    let _ = dispose_fn.call(&mut plugin.store, ());
}

fn collect_manifest_effects(
    plugin_id: &str,
    generation: u64,
    manifest: &PluginManifest,
) -> Vec<PluginEffect> {
    let mut out = Vec::new();
    for c in &manifest.commands {
        out.push(PluginEffect {
            plugin_id: plugin_id.to_string(),
            generation,
            kind: PluginEffectKind::Command,
            key: c.name.clone(),
        });
    }
    for v in &manifest.views {
        out.push(PluginEffect {
            plugin_id: plugin_id.to_string(),
            generation,
            kind: PluginEffectKind::View,
            key: v.name.clone(),
        });
    }
    for h in &manifest.hooks {
        out.push(PluginEffect {
            plugin_id: plugin_id.to_string(),
            generation,
            kind: PluginEffectKind::Hook,
            key: h.clone(),
        });
    }
    for m in &manifest.middleware {
        out.push(PluginEffect {
            plugin_id: plugin_id.to_string(),
            generation,
            kind: PluginEffectKind::Middleware,
            key: m.clone(),
        });
    }
    for m in &manifest.macros {
        out.push(PluginEffect {
            plugin_id: plugin_id.to_string(),
            generation,
            kind: PluginEffectKind::Macro,
            key: m.name.clone(),
        });
    }
    for v in &manifest.variables {
        out.push(PluginEffect {
            plugin_id: plugin_id.to_string(),
            generation,
            kind: PluginEffectKind::Variable,
            key: v.name.clone(),
        });
    }
    for t in &manifest.toolsets {
        out.push(PluginEffect {
            plugin_id: plugin_id.to_string(),
            generation,
            kind: PluginEffectKind::Toolset,
            key: t.id.clone(),
        });
    }
    for s in &manifest.seams {
        out.push(PluginEffect {
            plugin_id: plugin_id.to_string(),
            generation,
            kind: PluginEffectKind::Seam,
            key: format!("{}:{}", s.seam, s.key),
        });
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn apply_manifest_app_declarations(
    plugin_id: &str,
    permissions: &[String],
    data: &BTreeMap<String, DataValue>,
    settings_decl: &[Variant],
    known_views: &[String],
    host: &Rc<RefCell<dyn Host>>,
    staged_app: &mut AppState,
    manifest: &PluginManifest,
) -> Result<(), String> {
    let mut data_cache = HashMap::new();
    let mut reads = None;
    let mut dctx = DispatchCtx {
        plugin_id,
        permissions,
        data,
        data_cache: &mut data_cache,
        settings_decl,
        host,
        no_writes: false,
        loading: true,
        reads: &mut reads,
        app: staged_app,
        known_views,
    };

    for c in &manifest.contributions {
        match dispatch_host_call(&mut dctx, "app.contribute", c) {
            HostOutcome::Ok(_) => {}
            HostOutcome::Err(e) => return Err(e),
            HostOutcome::Suspend { kind, .. } => {
                return Err(format!(
                    "unexpected suspend `{kind}` in manifest contribution"
                ));
            }
        }
    }
    for d in &manifest.decorators {
        let mut obj = serde_json::Map::new();
        obj.insert("id".into(), serde_json::json!(d.id));
        obj.insert("slot".into(), serde_json::json!(d.slot));
        obj.insert("cardinality".into(), serde_json::json!(d.cardinality));
        obj.insert("priority".into(), serde_json::json!(d.priority));
        obj.insert("view".into(), serde_json::json!(d.view));
        if let Some(order) = d.order {
            obj.insert("order".into(), serde_json::json!(order));
        }
        if !d.entry_key.trim().is_empty() {
            obj.insert("entryKey".into(), serde_json::json!(d.entry_key));
        }
        if !d.params.is_null() {
            obj.insert("params".into(), d.params.clone());
        }
        let args = serde_json::Value::Object(obj);
        match dispatch_host_call(&mut dctx, "app.decorate", &args) {
            HostOutcome::Ok(_) => {}
            HostOutcome::Err(e) => return Err(e),
            HostOutcome::Suspend { kind, .. } => {
                return Err(format!("unexpected suspend `{kind}` in manifest decorator"));
            }
        }
    }
    for r in &manifest.replace_views {
        match dispatch_host_call(&mut dctx, "app.replaceView", r) {
            HostOutcome::Ok(_) => {}
            HostOutcome::Err(e) => return Err(e),
            HostOutcome::Suspend { kind, .. } => {
                return Err(format!(
                    "unexpected suspend `{kind}` in manifest replaceView"
                ));
            }
        }
    }
    for rule in &manifest.input_rules {
        match dispatch_host_call(&mut dctx, "app.inputRule", rule) {
            HostOutcome::Ok(_) => {}
            HostOutcome::Err(e) => return Err(e),
            HostOutcome::Suspend { kind, .. } => {
                return Err(format!("unexpected suspend `{kind}` in manifest inputRule"));
            }
        }
    }
    for style in &manifest.tag_styles {
        match dispatch_host_call(&mut dctx, "app.tagStyle", style) {
            HostOutcome::Ok(_) => {}
            HostOutcome::Err(e) => return Err(e),
            HostOutcome::Suspend { kind, .. } => {
                return Err(format!("unexpected suspend `{kind}` in manifest tagStyle"));
            }
        }
    }
    if let Some(theme) = &manifest.theme
        && !theme.is_null()
    {
        match dispatch_host_call(&mut dctx, "app.theme", theme) {
            HostOutcome::Ok(_) => {}
            HostOutcome::Err(e) => return Err(e),
            HostOutcome::Suspend { kind, .. } => {
                return Err(format!("unexpected suspend `{kind}` in manifest theme"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_extensions::host::{BlockQuery, HostError};

    struct DummyHost;
    impl Host for DummyHost {
        fn pages(&mut self, _tag: &str) -> Vec<String> {
            Vec::new()
        }
        fn read(&mut self, _page: &str) -> Option<String> {
            None
        }
        fn page(&mut self, _page: &str) -> VariantMap {
            VariantMap::new()
        }
        fn blocks(&mut self, _query: &BlockQuery) -> Vec<Variant> {
            Vec::new()
        }
        fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
            Vec::new()
        }
        fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, HostError> {
            Err("unused".into())
        }
        fn write(&mut self, _ext: &str, _page: &str, _content: &str) -> Result<(), HostError> {
            Ok(())
        }
        fn append_to_journal(
            &mut self,
            _ext: &str,
            _date: &str,
            _markdown: &str,
        ) -> Result<(), HostError> {
            Ok(())
        }
        fn replace_block(
            &mut self,
            _ext: &str,
            _reference: &str,
            _text: &str,
            _task: Option<&str>,
        ) -> Result<String, HostError> {
            Ok(String::new())
        }
        fn today(&mut self) -> String {
            "2026-11-13".into()
        }
        fn language(&mut self) -> String {
            "en".into()
        }
        fn ui_language(&mut self) -> String {
            "en".into()
        }
        fn timer(&mut self, _ext: &str, _seconds: i64, _label: &str) {}
        fn log(&mut self, _ext: &str, _message: &str) {}
    }

    fn leb_u32(mut v: u32, out: &mut Vec<u8>) {
        loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }

    fn leb_i64(mut v: i64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            let done = (v == 0 && (b & 0x40) == 0) || (v == -1 && (b & 0x40) != 0);
            if done {
                out.push(b);
                break;
            }
            out.push(b | 0x80);
        }
    }

    fn push_section(wasm: &mut Vec<u8>, id: u8, body: &[u8]) {
        wasm.push(id);
        leb_u32(body.len() as u32, wasm);
        wasm.extend_from_slice(body);
    }

    fn push_name(out: &mut Vec<u8>, s: &str) {
        leb_u32(s.len() as u32, out);
        out.extend_from_slice(s.as_bytes());
    }

    fn push_func_body(code: &mut Vec<u8>, expr: &[u8]) {
        // 0 locals + expr
        let mut body = Vec::with_capacity(1 + expr.len());
        body.push(0x00);
        body.extend_from_slice(expr);
        leb_u32(body.len() as u32, code);
        code.extend_from_slice(&body);
    }

    fn i64_const_expr(val: i64) -> Vec<u8> {
        let mut out = vec![0x42];
        leb_i64(val, &mut out);
        out
    }

    /// Builds a minimal valid WASM module with 1 page linear memory, 1 mutable i32 global (0),
    /// active data segments at offset 1024 (`manifest_json`) and 2048 (`resp_json`), and custom
    /// function bodies for `brulion_alloc`, `brulion_manifest`, and `brulion_call`.
    fn build_test_wasm(
        manifest_json: &[u8],
        resp_json: &[u8],
        alloc_expr: &[u8],
        manifest_expr: &[u8],
        call_expr: &[u8],
    ) -> Vec<u8> {
        let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

        // Section 1: Type (3 function types)
        let types: &[u8] = &[
            0x03, // count
            0x60, 0x01, 0x7f, 0x01, 0x7f, // (i32) -> i32
            0x60, 0x00, 0x01, 0x7e, // () -> i64
            0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7e, // (i32, i32) -> i64
        ];
        push_section(&mut wasm, 1, types);

        // Section 3: Function (types 0, 1, 2)
        push_section(&mut wasm, 3, &[0x03, 0x00, 0x01, 0x02]);

        // Section 5: Memory (min 1 page)
        push_section(&mut wasm, 5, &[0x01, 0x00, 0x01]);

        // Section 6: Global (1 mutable i32 initialized to 0)
        push_section(&mut wasm, 6, &[0x01, 0x7f, 0x01, 0x41, 0x00, 0x0b]);

        // Section 7: Export
        let mut exports = vec![0x04];
        push_name(&mut exports, EXPORT_MEMORY);
        exports.extend_from_slice(&[0x02, 0x00]);
        push_name(&mut exports, EXPORT_ALLOC);
        exports.extend_from_slice(&[0x00, 0x00]);
        push_name(&mut exports, EXPORT_MANIFEST);
        exports.extend_from_slice(&[0x00, 0x01]);
        push_name(&mut exports, EXPORT_CALL);
        exports.extend_from_slice(&[0x00, 0x02]);
        push_section(&mut wasm, 7, &exports);

        // Section 10: Code
        let mut code = vec![0x03];
        push_func_body(&mut code, alloc_expr);
        push_func_body(&mut code, manifest_expr);
        push_func_body(&mut code, call_expr);
        push_section(&mut wasm, 10, &code);

        // Section 11: Data (manifest at 1024, resp at 2048)
        let mut data = vec![0x02];
        // seg 0: mem 0, i32.const 1024, end
        data.push(0x00);
        data.push(0x41);
        leb_i64(1024, &mut data);
        data.push(0x0b);
        leb_u32(manifest_json.len() as u32, &mut data);
        data.extend_from_slice(manifest_json);
        // seg 1: mem 0, i32.const 2048, end
        data.push(0x00);
        data.push(0x41);
        leb_i64(2048, &mut data);
        data.push(0x0b);
        leb_u32(resp_json.len() as u32, &mut data);
        data.extend_from_slice(resp_json);
        push_section(&mut wasm, 11, &data);

        wasm
    }

    fn start_test_engine(limits: WasmLimits) -> WasmEngine {
        let engine = WasmEngine::new();
        let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(DummyHost));
        engine.start(host, limits).unwrap();
        engine
    }

    #[test]
    fn hostile_brulion_alloc_timeout_oom_and_trap_classify_and_poison() {
        let manifest = br#"{"commands":[{"name":"go"}]}"#;
        let ok_resp = br#"{"ok":true,"value":"hi"}"#;
        let mut manifest_expr = i64_const_expr(pack_u32_pair(1024, manifest.len() as u32));
        manifest_expr.push(0x0b);
        let mut call_expr = i64_const_expr(pack_u32_pair(2048, ok_resp.len() as u32));
        call_expr.push(0x0b);

        // 1. Infinite loop inside brulion_alloc -> Status::Timeout + poisoned
        let loop_alloc = [0x03, 0x40, 0x0c, 0x00, 0x0b, 0x41, 0x00, 0x0b];
        let wasm_loop = build_test_wasm(manifest, ok_resp, &loop_alloc, &manifest_expr, &call_expr);
        let engine = start_test_engine(WasmLimits {
            fuel: 100_000,
            memory_bytes: 2 << 20,
            table_elements: 1000,
        });
        assert!(engine.load(&WasmPlugin::new("loop-alloc", wasm_loop)).ok());
        let res = engine.run_command("loop-alloc", "go", &VariantMap::new());
        assert_eq!(res.status, Status::Timeout, "{res:?}");
        assert!(
            engine.runtime.borrow().as_ref().unwrap().plugins["loop-alloc"].poisoned,
            "plugin must be poisoned after OutOfFuel in brulion_alloc"
        );

        // 2. OOM inside brulion_alloc returning null (0) -> Status::OutOfMemory + poisoned
        let mut oom_null_alloc = vec![0x41];
        leb_i64(10_000, &mut oom_null_alloc); // grow by 10,000 pages (> 2 MiB limit)
        oom_null_alloc.extend_from_slice(&[0x40, 0x00, 0x1a, 0x41, 0x00, 0x0b]);
        let wasm_oom_null = build_test_wasm(
            manifest,
            ok_resp,
            &oom_null_alloc,
            &manifest_expr,
            &call_expr,
        );
        assert!(
            engine
                .load(&WasmPlugin::new("oom-null", wasm_oom_null))
                .ok()
        );
        let res = engine.run_command("oom-null", "go", &VariantMap::new());
        assert_eq!(res.status, Status::OutOfMemory, "{res:?}");
        assert!(
            engine.runtime.borrow().as_ref().unwrap().plugins["oom-null"].poisoned,
            "plugin must be poisoned after null return in brulion_alloc"
        );

        // 3. OOM inside brulion_alloc aborting with unreachable -> Status::OutOfMemory + poisoned
        let mut oom_abort_alloc = vec![0x41];
        leb_i64(10_000, &mut oom_abort_alloc);
        oom_abort_alloc.extend_from_slice(&[0x40, 0x00, 0x1a, 0x00, 0x0b]);
        let wasm_oom_abort = build_test_wasm(
            manifest,
            ok_resp,
            &oom_abort_alloc,
            &manifest_expr,
            &call_expr,
        );
        assert!(
            engine
                .load(&WasmPlugin::new("oom-abort", wasm_oom_abort))
                .ok()
        );
        let res = engine.run_command("oom-abort", "go", &VariantMap::new());
        assert_eq!(res.status, Status::OutOfMemory, "{res:?}");
        assert!(
            engine.runtime.borrow().as_ref().unwrap().plugins["oom-abort"].poisoned,
            "plugin must be poisoned after OOM abort in brulion_alloc"
        );

        // 4. Plain trap inside brulion_alloc -> Status::Error + poisoned
        let trap_alloc = [0x00, 0x0b]; // unreachable
        let wasm_trap = build_test_wasm(manifest, ok_resp, &trap_alloc, &manifest_expr, &call_expr);
        assert!(engine.load(&WasmPlugin::new("trap-alloc", wasm_trap)).ok());
        let res = engine.run_command("trap-alloc", "go", &VariantMap::new());
        assert_eq!(res.status, Status::Error, "{res:?}");
        assert!(
            engine.runtime.borrow().as_ref().unwrap().plugins["trap-alloc"].poisoned,
            "plugin must be poisoned after trap in brulion_alloc"
        );
    }

    /// `tests/fixtures/listener.wasm`, which the app's own tests load as a plugin note: a plugin
    /// that only reacts.
    #[test]
    fn a_plugin_that_only_reacts_says_to_what_and_answers() {
        let manifest = r#"{"name":"Słuchacz","hooks":["task","save"]}"#.as_bytes();
        let resp = r#"{"ok":true,"value":"Żółw słyszy"}"#.as_bytes();
        let mut alloc_expr = vec![0x41];
        leb_i64(8192, &mut alloc_expr);
        alloc_expr.push(0x0b);
        let mut manifest_expr = i64_const_expr(pack_u32_pair(1024, manifest.len() as u32));
        manifest_expr.push(0x0b);
        let mut call_expr = i64_const_expr(pack_u32_pair(2048, resp.len() as u32));
        call_expr.push(0x0b);
        let wasm = build_test_wasm(manifest, resp, &alloc_expr, &manifest_expr, &call_expr);
        assert_eq!(wasm, include_bytes!("../tests/fixtures/listener.wasm"));

        let told = crate::sandbox::inspect_wasm_manifest("s", &wasm, "pl").expect("its manifest");
        assert_eq!(told.hooks, ["task", "save"]);

        let engine = start_test_engine(WasmLimits::default());
        assert!(engine.load(&WasmPlugin::new("s", wasm)).ok());
        let events = |of: &str| -> Vec<String> {
            let hooks = engine.hooks(of).into_iter();
            hooks.map(|h| h.event).collect()
        };
        assert_eq!(events(""), ["task", "save"]);
        assert_eq!(events("save"), ["save"]);
        let heard = engine.run_hook("s", "task", &VariantMap::new());
        assert_eq!(heard.value.to_qstring(), "Żółw słyszy", "{heard:?}");
        let other = engine.run_hook("s", "change", &VariantMap::new());
        assert_eq!(other.status, Status::NotFound);
    }

    #[test]
    fn a_reaction_of_a_plugin_gets_the_event_and_its_fields() {
        // A plugin that answers with the request it got: `{"ok":true,"value":` before the place
        // where the request is put, and a `}` written after it.
        let manifest = br#"{"hooks":["task"]}"#;
        let before = br#"{"ok":true,"value":"#;
        let request_at = 2048 + before.len();
        let mut alloc_expr = vec![0x41];
        leb_i64(request_at as i64, &mut alloc_expr);
        alloc_expr.push(0x0b);
        let mut manifest_expr = i64_const_expr(pack_u32_pair(1024, manifest.len() as u32));
        manifest_expr.push(0x0b);
        // local.get 0, local.get 1, i32.add, i32.const '}', i32.store8
        let mut call_expr = vec![0x20, 0x00, 0x20, 0x01, 0x6a, 0x41];
        leb_i64(i64::from(b'}'), &mut call_expr);
        call_expr.extend_from_slice(&[0x3a, 0x00, 0x00]);
        call_expr.extend(i64_const_expr(pack_u32_pair(2048, before.len() as u32 + 1)));
        // local.get 1, i64.extend_i32_u, i64.add
        call_expr.extend_from_slice(&[0x20, 0x01, 0xad, 0x7c, 0x0b]);
        let wasm = build_test_wasm(manifest, before, &alloc_expr, &manifest_expr, &call_expr);

        let engine = start_test_engine(WasmLimits::default());
        assert!(engine.load(&WasmPlugin::new("s", wasm)).ok());
        let event = VariantMap::from([
            ("plain".to_owned(), vtext("Nakarmić żółwia")),
            ("source".to_owned(), vtext("app")),
        ]);
        let got = engine.run_hook("s", "task", &event);
        assert_eq!(got.value.get("kind").to_qstring(), "hook", "{got:?}");
        assert_eq!(got.value.get("name").to_qstring(), "task");
        assert_eq!(got.value.get("params").to_map(), event);
    }

    #[test]
    fn reinstantiate_reruns_manifest_and_unload_clears_data_cache() {
        let manifest = br#"{"commands":[{"name":"check"}]}"#;
        let ok_resp = br#"{"ok":true,"value":"ok"}"#;

        // alloc returns static buffer at 4096
        let mut alloc_expr = vec![0x41];
        leb_i64(4096, &mut alloc_expr);
        alloc_expr.push(0x0b);

        // manifest sets global 0 = 1 and returns manifest slice
        let mut manifest_expr = vec![0x41, 0x01, 0x24, 0x00]; // i32.const 1; global.set 0
        manifest_expr.extend(i64_const_expr(pack_u32_pair(1024, manifest.len() as u32)));
        manifest_expr.push(0x0b);

        // call traps if global 0 == 0 (proving brulion_manifest ran after reinstantiate!)
        let mut call_expr = vec![
            0x23, 0x00, // global.get 0
            0x45, // i32.eqz
            0x04, 0x40, // if (void)
            0x00, // unreachable
            0x0b, // end
        ];
        call_expr.extend(i64_const_expr(pack_u32_pair(2048, ok_resp.len() as u32)));
        call_expr.push(0x0b);

        let wasm = build_test_wasm(manifest, ok_resp, &alloc_expr, &manifest_expr, &call_expr);
        let engine = start_test_engine(WasmLimits::default());
        assert!(engine.load(&WasmPlugin::new("reinit", wasm)).ok());

        // Poison the plugin so the next call triggers `reinstantiate`.
        engine
            .runtime
            .borrow_mut()
            .as_mut()
            .unwrap()
            .plugins
            .get_mut("reinit")
            .unwrap()
            .poisoned = true;

        // If `reinstantiate` did NOT re-run `brulion_manifest()`, global 0 would remain 0 and
        // `brulion_call` would trap with `unreachable`!
        let r = engine.run_command("reinit", "check", &VariantMap::new());
        assert!(
            r.ok() && r.value.to_qstring() == "ok",
            "reinstantiate must re-run brulion_manifest: {r:?}"
        );

        // Populate data_cache entries for "reinit" and "other", then unload "reinit".
        {
            let guard = engine.runtime.borrow();
            let rt = guard.as_ref().unwrap();
            let mut cache = rt.shared.data_cache.borrow_mut();
            cache.insert("reinit/catalog".into(), vtext("v1"));
            cache.insert("other/catalog".into(), vtext("keep"));
        }
        engine.unload("reinit");
        {
            let guard = engine.runtime.borrow();
            let rt = guard.as_ref().unwrap();
            let cache = rt.shared.data_cache.borrow();
            assert!(
                !cache.contains_key("reinit/catalog"),
                "unload must clear plugin entries from data_cache"
            );
            assert!(
                cache.contains_key("other/catalog"),
                "unload must not clear unrelated plugins' data_cache entries"
            );
        }
    }
}
