//! Dry-run sandbox validation for WASM plugins and special-folder WASM plugin notes.

use std::cell::RefCell;
use std::rc::Rc;

use brulion_extensions::appapi::{Contribution, InputRule, TagStyle, ViewReplacement};
use brulion_extensions::builtin::{builtin_extension, builtin_for};
use brulion_extensions::host::{BlockQuery, Host, HostError};
use brulion_extensions::notebookhost::{NotebookHost, Options};
use brulion_extensions::{CommandInfo, ThemeInfo, Variant, VariantMap, ViewInfo, vmap, vtext};
use brulion_index::VaultIndex;
use brulion_markdown::parse_note;
use brulion_notebook::dialect_config;
use brulion_vault::Vault;

use crate::engine::{WasmEngine, WasmLimits, WasmPlugin, compile_module, new_wasmi_engine};
use crate::page::{
    WasmPayloadSource, is_wasm_plugin_folder, read_wasm_plugin_page, wasm_plugin_hash,
};
use wasmi::{Engine as WasmiEngine, Module as WasmiModule};

/// Loads `plugin` in a fresh [`WasmEngine`] over a dry-run [`NotebookHost`] and returns a
/// diagnostic report (`ok`, `error`, `status`, `commands`, `views`, `hooks`, `macros`,
/// `variables`, `printed`, `writes`).
pub fn check_wasm_plugin(
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    plugin: &WasmPlugin,
    host: &Options,
    limits: WasmLimits,
) -> VariantMap {
    let mut out = VariantMap::new();
    out.insert("ok".into(), Variant::Bool(false));

    let mut options = host.clone();
    options.dry_run = true;
    let printed: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let notebook = Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
    {
        let printed = printed.clone();
        notebook.borrow_mut().on_log = Some(Box::new(move |_, text| {
            printed.borrow_mut().push(text.to_string());
        }));
    }

    let engine = WasmEngine::new();
    if let Err(err) = engine.start(notebook.clone(), limits) {
        out.insert("status".into(), vtext("error"));
        out.insert("error".into(), vtext(err));
        return out;
    }

    let r = engine.load(plugin);
    out.insert("ok".into(), Variant::Bool(r.ok()));
    if r.ok() {
        let commands: Vec<Variant> = engine
            .commands()
            .into_iter()
            .filter(|c| c.extension == plugin.id)
            .map(|c| {
                vmap([
                    ("name", vtext(c.name)),
                    ("label", vtext(c.label)),
                    ("block", Variant::Bool(c.needs_block)),
                ])
            })
            .collect();
        let views: Vec<Variant> = engine
            .views()
            .into_iter()
            .filter(|v| v.extension == plugin.id)
            .map(|v| {
                vmap([
                    ("name", vtext(v.name)),
                    ("label", vtext(v.label)),
                    ("icon", vtext(v.icon)),
                    ("actions", Variant::StringList(v.actions)),
                ])
            })
            .collect();
        let hooks: Vec<String> = engine
            .hooks("")
            .into_iter()
            .filter(|h| h.extension == plugin.id)
            .map(|h| h.event)
            .collect();
        let macros: Vec<Variant> = engine
            .macros()
            .into_iter()
            .filter(|m| m.extension == plugin.id)
            .map(|m| {
                vmap([
                    ("name", vtext(m.name)),
                    ("description", vtext(m.description)),
                    ("args", Variant::StringList(m.arguments)),
                    ("example", vtext(m.example)),
                ])
            })
            .collect();
        let variables: Vec<Variant> = engine
            .variables()
            .into_iter()
            .filter(|v| v.extension == plugin.id)
            .map(|v| {
                vmap([
                    ("name", vtext(v.name)),
                    ("description", vtext(v.description)),
                ])
            })
            .collect();
        out.insert("commands".into(), Variant::List(commands));
        out.insert("views".into(), Variant::List(views));
        out.insert("hooks".into(), Variant::StringList(hooks));
        out.insert("macros".into(), Variant::List(macros));
        out.insert("variables".into(), Variant::List(variables));
    } else {
        out.insert("status".into(), vtext(r.status.name()));
        out.insert("error".into(), vtext(r.error));
    }

    out.insert(
        "printed".into(),
        Variant::StringList(printed.borrow().clone()),
    );
    let writes: Vec<Variant> = notebook
        .borrow()
        .dry_writes()
        .iter()
        .map(|w| {
            vmap([
                ("path", vtext(&w.path)),
                ("created", Variant::Bool(!w.existed)),
                ("before", vtext(&w.before)),
                ("after", vtext(&w.after)),
            ])
        })
        .collect();
    if !writes.is_empty() {
        out.insert("writes".into(), Variant::List(writes));
    }
    out
}

/// Validates a WASM plugin Markdown note at `path` inside the special plugin folder.
pub fn check_wasm_plugin_page(
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    path: &str,
    content: &str,
    host: &Options,
    limits: WasmLimits,
) -> VariantMap {
    if !is_wasm_plugin_folder(path) {
        let mut out = VariantMap::new();
        out.insert("ok".into(), Variant::Bool(false));
        out.insert("isWasmPlugin".into(), Variant::Bool(false));
        out.insert("status".into(), vtext("error"));
        out.insert(
            "error".into(),
            vtext("WASM plugin notes must live inside the special folder (Plugins/ or Wtyczki/)"),
        );
        return out;
    }

    let note = {
        let config = dialect_config(vault.borrow().config());
        let zone = index.borrow().time_zone().clone();
        parse_note(path, content, &config, &zone)
    };
    let mut page = read_wasm_plugin_page(path, &note, content);
    let builtin = builtin_for(if page.overrides.is_empty() {
        &page.id
    } else {
        &page.overrides
    });

    let (bytes_opt, hash) = match &page.payload {
        WasmPayloadSource::Embedded { bytes, .. } => (Some(bytes.clone()), page.hash.clone()),
        WasmPayloadSource::CompanionFile(rel) => match vault.borrow_mut().read_binary(rel) {
            Some(bytes) => match page.verify_bytes(&bytes) {
                Ok(()) => {
                    let h = wasm_plugin_hash(&bytes, &page.permissions);
                    (Some(bytes), h)
                }
                Err(err) => {
                    page.problems.push(err);
                    (None, String::new())
                }
            },
            None => (None, String::new()),
        },
        WasmPayloadSource::Missing => (None, String::new()),
    };

    let mut out = match bytes_opt {
        Some(bytes) => {
            let mut plugin = WasmPlugin {
                id: if builtin.is_empty() {
                    page.id.clone()
                } else {
                    builtin.clone()
                },
                name: page.title.clone(),
                bytes,
                permissions: page.permissions.clone(),
                data: Default::default(),
                ephemeral: false,
            };
            if !builtin.is_empty() {
                plugin.data = builtin_extension(&builtin).data;
            }
            check_wasm_plugin(vault, index, &plugin, host, limits)
        }
        None => {
            let mut m = VariantMap::new();
            m.insert("ok".into(), Variant::Bool(false));
            m.insert("status".into(), vtext("error"));
            let err = page
                .problems
                .first()
                .cloned()
                .unwrap_or_else(|| "missing WASM payload".into());
            m.insert("error".into(), vtext(err));
            m
        }
    };

    out.insert("isWasmPlugin".into(), Variant::Bool(true));
    out.insert(
        "id".into(),
        vtext(if builtin.is_empty() {
            &page.id
        } else {
            &builtin
        }),
    );
    out.insert("title".into(), vtext(&page.title));
    out.insert("path".into(), vtext(&page.path));
    out.insert("description".into(), vtext(&page.description));
    out.insert("permissions".into(), Variant::StringList(page.permissions));
    out.insert("problems".into(), Variant::StringList(page.problems));
    out.insert("codeHash".into(), vtext(hash));
    if !builtin.is_empty() {
        out.insert("overrides".into(), vtext(builtin));
    }
    out
}

/// Summary of commands, views, and `brulion.app.*` declarations declared by a compiled `.wasm`
/// plugin during manifest loading.
#[derive(Debug, Clone, Default)]
pub struct WasmInspectSummary {
    pub abi_version: i32,
    pub version: String,
    pub description: String,
    pub requires: Vec<String>,
    pub source_lang: String,
    pub declared_caps: Vec<String>,
    pub commands: Vec<CommandInfo>,
    pub views: Vec<ViewInfo>,
    pub contributions: Vec<Contribution>,
    pub decorators: Vec<crate::host_dispatch::AppDecorator>,
    pub themes: Vec<ThemeInfo>,
    pub input_rules: Vec<InputRule>,
    pub tag_styles: Vec<TagStyle>,
    pub view_replacements: Vec<ViewReplacement>,
    /// The settings its manifest declares (`settings`), as written there: what
    /// `brulion.setting` reads with these defaults (docs/EXTENSIONS.md "Settings").
    pub settings: Vec<Variant>,
    /// The events it reacts to (`hooks`).
    pub hooks: Vec<String>,
    pub middleware: Vec<String>,
    pub middleware_priority: i32,
    pub toolset_ids: Vec<String>,
    pub toolsets: Vec<crate::abi::ManifestToolset>,
    pub seam_keys: Vec<String>,
    pub seams: Vec<crate::abi::ManifestSeam>,
    pub docs_topics: Vec<String>,
}

struct ManifestProbeHost {
    language: String,
}

impl Host for ManifestProbeHost {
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
        Err("probe host".into())
    }
    fn write(&mut self, _extension: &str, _page: &str, _content: &str) -> Result<(), HostError> {
        Err("read-only probe".into())
    }
    fn append_to_journal(
        &mut self,
        _extension: &str,
        _date: &str,
        _markdown: &str,
    ) -> Result<(), HostError> {
        Err("read-only probe".into())
    }
    fn replace_block(
        &mut self,
        _extension: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, HostError> {
        Err("read-only probe".into())
    }
    fn today(&mut self) -> String {
        "2026-01-01".into()
    }
    fn language(&mut self) -> String {
        self.language.clone()
    }
    fn ui_language(&mut self) -> String {
        self.language.clone()
    }
    fn timer(&mut self, _extension: &str, _seconds: i64, _label: &str) {}
    fn log(&mut self, _extension: &str, _message: &str) {}
}

/// Quickly instantiates `bytes` against a read-only probe host to inspect its declared commands,
/// views, and `brulion.app.*` declarations without opening a full `NotebookHost`.
pub fn inspect_wasm_manifest(
    id: &str,
    bytes: &[u8],
    language: &str,
) -> Result<WasmInspectSummary, String> {
    let wasmi_engine = new_wasmi_engine();
    let module = compile_module(&wasmi_engine, id, bytes)?;
    inspect_wasm_compiled(&wasmi_engine, id, id, &[], module, language)
}

/// Instantiates a pre-compiled [`WasmiModule`] against a read-only probe host with explicit
/// `permissions` to inspect its commands, views, and declarative `brulion.app.*` registrations
/// (`contribute`, `theme`, `inputRule`, `tagStyle`, `replaceView`).
pub fn inspect_wasm_compiled(
    wasmi_engine: &WasmiEngine,
    id: &str,
    name: &str,
    permissions: &[String],
    module: WasmiModule,
    language: &str,
) -> Result<WasmInspectSummary, String> {
    let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(ManifestProbeHost {
        language: language.to_string(),
    }));
    let engine = WasmEngine::new();
    engine.start_with_engine(wasmi_engine.clone(), host, WasmLimits::default())?;
    let mut plugin = WasmPlugin::new(id, Vec::new()).permissions(permissions.iter().cloned());
    plugin.name = name.to_string();
    let loaded = engine.load_compiled(&plugin, module);
    if !loaded.ok() {
        return Err(loaded.error);
    }
    // As the manifest registers them, not by name: the first is the one a place with room for a
    // single command shows (the phone's keyboard bar).
    let mut commands = engine.commands();
    let manifest = engine.manifest_of(id);
    if let Some(ref m) = manifest {
        commands.sort_by_key(|c| m.commands.iter().position(|mc| mc.name == c.name));
    }
    let m = manifest.unwrap_or_default();
    Ok(WasmInspectSummary {
        abi_version: engine
            .abi_version_of(id)
            .unwrap_or(crate::abi::ABI_VERSION_V1),
        version: m.version,
        description: m.description,
        requires: m.requires,
        source_lang: m.source_lang,
        declared_caps: m.declared_caps,
        commands,
        views: engine.views(),
        contributions: engine.contributions(""),
        decorators: engine.decorators(""),
        themes: engine.themes(),
        input_rules: engine.input_rules(),
        tag_styles: engine.tag_styles(),
        view_replacements: engine.view_replacements(),
        settings: engine.settings_of(id),
        hooks: engine.hooks("").into_iter().map(|h| h.event).collect(),
        middleware: m.middleware,
        middleware_priority: m.middleware_priority,
        toolset_ids: m.toolsets.iter().map(|t| t.id.clone()).collect(),
        toolsets: m.toolsets,
        seam_keys: m
            .seams
            .iter()
            .map(|s| format!("{}:{}", s.seam, s.key))
            .collect(),
        seams: m.seams,
        docs_topics: m.docs.map(|d| d.topics).unwrap_or_default(),
    })
}
