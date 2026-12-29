//! Cross-platform, `Send + Sync`-safe WebAssembly extension runtime cache, declarative
//! `brulion.app.*` overlay aggregator, and shared `viewtree -> ExtNodeDto` serializer.
//!
//! Because `AppShell` must remain `Send + 'static` (`src-tauri` stores it behind a `Mutex`) while
//! `WasmEngine` and `NotebookHost` hold `Rc<RefCell<_>>` (`!Send`), `AppShell` keeps only
//! `Send + Sync` state here (`wasmi::Engine`, pre-compiled `wasmi::Module`s, cached manifest
//! summaries, and optional host-pushed Luau overlays) and instantiates stack-local `WasmEngine`s
//! on demand (< 1 ms from cached modules) identically on Desktop, Android, and Browser WASM.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::appapi::Contribution;
use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::viewtree::{
    self, CardPart, ChartKind, CheckState, Control, Line, LineContent, MenuItem, Target, TextSize,
    check_state_name, day_state_name, tone_name,
};
use brulion_extensions::{CommandInfo, Variant, VariantMap};
use brulion_host::Clock;
use brulion_index::VaultIndex;
use brulion_notebook::build_index;
use brulion_vault::{ChangeSource, Vault, VaultClock, VaultFs};
use brulion_wasm_plugins::{
    WasmEngine, WasmInspectSummary, WasmLimits, WasmPlugin, WasmiEngine, WasmiModule,
    builtin_wasm_plugin, compile_module, inspect_wasm_compiled, is_wasm_plugin_folder,
    is_wasm_plugin_page, new_wasmi_engine, variant_to_json,
};
use jiff::tz::TimeZone;
use serde_json::{Value as JsonValue, json};

use crate::ext_registry::{
    builtin_extension_title, canonical_extension_id, is_builtin_extension_id,
    is_extension_enabled_for_vault,
};
use crate::extensions_m9b::{ExtensionApproval, is_extension_approved, verify_extension_approval};
use crate::protocol::{
    ExtensionAppOverlayDto, ExtensionCommandRef, ExtensionContributionDto, ExtensionDestinationDto,
    ExtensionInputRuleDto, ExtensionPaletteCommandDto, ExtensionSandboxRenderViewParams,
    ExtensionSandboxRenderViewResult, ExtensionTagStyleDto, ExtensionViewRef,
    ExtensionViewReplacementDto, UiLanguage,
};
use crate::theme::theme_layer_css_variables;
use crate::vault_ops::sync_vault_events;

/// The longest label (or extension title) the palette and the navigation show of an extension, in
/// characters: as a label of `brulion.app.contribute`.
pub const MAX_EXTENSION_LABEL_CHARS: usize = 100;

/// The most commands the palette takes of one extension.
pub const MAX_PALETTE_COMMANDS: usize = 256;

/// A text an extension names something with, as the app's own lists show it: one line, no control
/// characters and none that is invisible or turns the direction of the text around it, at most
/// [`MAX_EXTENSION_LABEL_CHARS`] long; `fallback`, cleaned the same way, when nothing is left.
pub fn one_line_label(raw: &str, fallback: &str) -> String {
    let clean = |text: &str| {
        let mut out = String::new();
        let mut chars = 0usize;
        let mut gap = false;
        for c in text.chars() {
            if c.is_whitespace() || c.is_control() {
                gap = !out.is_empty();
                continue;
            }
            if is_invisible_format(c) {
                continue;
            }
            let needed = 1 + usize::from(gap);
            if chars + needed > MAX_EXTENSION_LABEL_CHARS {
                if chars == MAX_EXTENSION_LABEL_CHARS {
                    out.pop();
                }
                out.push('…');
                return out;
            }
            if gap {
                out.push(' ');
                gap = false;
            }
            out.push(c);
            chars += needed;
        }
        out
    };
    let label = clean(raw);
    if label.is_empty() {
        clean(fallback)
    } else {
        label
    }
}

/// Characters that draw nothing but change how the text around them reads: direction marks,
/// overrides and isolates, zero-width spaces, invisible operators, tag characters. The zero-width
/// joiners stay: emoji and several scripts need them.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

/// What the compiled module of a built-in plugin is cached by.
pub(crate) fn builtin_module_hash(id: &str, plugin: &WasmPlugin) -> String {
    format!("builtin:{id}:{}", plugin.bytes.len())
}

/// The offered ones of an extension's `commands` as the palette shows them.
pub fn palette_commands<'a>(
    extension: &str,
    extension_title: &str,
    commands: impl IntoIterator<Item = &'a CommandInfo>,
) -> Vec<ExtensionPaletteCommandDto> {
    let title = one_line_label(extension_title, extension);
    commands
        .into_iter()
        .filter(|c| c.is_offered())
        .take(MAX_PALETTE_COMMANDS)
        .map(|c| ExtensionPaletteCommandDto {
            extension: extension.to_owned(),
            extension_title: title.clone(),
            command_id: c.name.clone(),
            label: one_line_label(&c.label, &c.name),
        })
        .collect()
}

/// Bridge `brulion_host::Clock` into `brulion_vault::VaultClock` for on-demand WASM host calls.
struct OverlayVaultClock {
    clock: Arc<dyn Clock>,
    time_zone: TimeZone,
}

impl VaultClock for OverlayVaultClock {
    fn now_ms(&self) -> i64 {
        self.clock.now_utc_ms()
    }

    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }
}

/// Result of verifying and inspecting one enabled user WASM plugin note during overlay
/// collection, returned to `build_extensions_list` so `extensions.list` reads each companion
/// `.wasm` binary at most once.
pub(crate) struct InspectedWasmPlugin {
    pub trusted: bool,
    pub summary: Option<WasmInspectSummary>,
}

/// Cached list of indexed WASM plugin note paths inside special folders (`Plugins/`, `Wtyczki/`,
/// `Erweiterungen/`) for a specific mounted vault index snapshot.
struct WasmPluginCandidatesCache {
    vault_root: String,
    index_serial: u64,
    index_version: i64,
    paths: Vec<String>,
}

/// `Send + Sync` extension runtime cache owned directly by `AppShell`.
pub struct ExtensionRuntimeState {
    wasmi_engine: WasmiEngine,
    module_cache: HashMap<(String, String), WasmiModule>,
    inspect_cache: HashMap<(String, String, String), WasmInspectSummary>,
    host_overlay: Option<ExtensionAppOverlayDto>,
    wasm_plugin_candidates: Option<WasmPluginCandidatesCache>,
    revision: u64,
    overlay_vault_scans: u64,
}

impl Default for ExtensionRuntimeState {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionRuntimeState {
    pub fn new() -> Self {
        Self {
            wasmi_engine: new_wasmi_engine(),
            module_cache: HashMap::new(),
            inspect_cache: HashMap::new(),
            host_overlay: None,
            wasm_plugin_candidates: None,
            revision: 1,
            overlay_vault_scans: 0,
        }
    }

    pub fn compiled_module_count(&self) -> usize {
        self.module_cache.len()
    }

    pub fn overlay_vault_scans(&self) -> u64 {
        self.overlay_vault_scans
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn wasmi_engine(&self) -> &WasmiEngine {
        &self.wasmi_engine
    }

    pub fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.wrapping_add(1).max(1);
        self.revision
    }

    pub fn clear_vault_caches(&mut self) {
        self.inspect_cache.clear();
        self.host_overlay = None;
        self.wasm_plugin_candidates = None;
        self.bump_revision();
    }

    /// Merge/replace an external host overlay (e.g. Desktop Luau VM `brulion.app.*` declarations).
    pub fn set_host_overlay(&mut self, overlay: Option<ExtensionAppOverlayDto>) -> u64 {
        self.host_overlay = overlay;
        self.bump_revision()
    }

    /// Whether `overlay` is what the host told last.
    pub fn has_host_overlay(&self, overlay: Option<&ExtensionAppOverlayDto>) -> bool {
        self.host_overlay.as_ref() == overlay
    }

    /// The commands `id` offers as the host's Luau VM registered them; `None` when that VM does
    /// not run it (another engine does, or nothing).
    pub fn host_commands(&self, id: &str) -> Option<Vec<ExtensionCommandRef>> {
        let overlay = self.host_overlay.as_ref()?;
        overlay.running.iter().any(|r| r == id).then(|| {
            overlay
                .commands
                .iter()
                .filter(|c| c.extension == id)
                .map(palette_command_ref)
                .collect()
        })
    }

    pub fn compile_or_cached(
        &mut self,
        id: &str,
        hash: &str,
        bytes: &[u8],
    ) -> Result<WasmiModule, String> {
        let key = (id.to_string(), hash.to_string());
        if let Some(module) = self.module_cache.get(&key) {
            return Ok(module.clone());
        }
        let module = compile_module(&self.wasmi_engine, id, bytes)?;
        // Cap cache size so pathological vaults cannot grow memory unboundedly.
        if self.module_cache.len() >= 64 {
            self.module_cache.clear();
        }
        self.module_cache.insert(key, module.clone());
        Ok(module)
    }

    pub fn inspect_wasm_cached(
        &mut self,
        id: &str,
        name: &str,
        hash: &str,
        permissions: &[String],
        bytes: &[u8],
        lang: UiLanguage,
    ) -> Result<WasmInspectSummary, String> {
        let lang_code = lang_code_of(lang);
        let perm_key = permissions.join(",");
        let cache_key = (
            id.to_string(),
            format!("{hash}:{perm_key}"),
            lang_code.to_string(),
        );
        if let Some(summary) = self.inspect_cache.get(&cache_key) {
            return Ok(summary.clone());
        }
        let module = self.compile_or_cached(id, hash, bytes)?;
        let summary =
            inspect_wasm_compiled(&self.wasmi_engine, id, name, permissions, module, lang_code)?;
        if self.inspect_cache.len() >= 128 {
            self.inspect_cache.clear();
        }
        self.inspect_cache.insert(cache_key, summary.clone());
        Ok(summary)
    }

    /// Inspect commands, views & declared settings of a built-in WASM plugin (cached by plugin
    /// ID + language).
    pub fn inspect_builtin_wasm(
        &mut self,
        builtin_id: &str,
        lang: UiLanguage,
    ) -> Option<WasmInspectSummary> {
        let wp = builtin_wasm_plugin(builtin_id)?;
        let title = builtin_extension_title(builtin_id, lang);
        let hash = builtin_module_hash(builtin_id, &wp);
        self.inspect_wasm_cached(builtin_id, &title, &hash, &wp.permissions, &wp.bytes, lang)
            .ok()
    }

    /// Resolve the list of indexed WASM plugin note paths inside `Plugins/` / `Wtyczki/` /
    /// `Erweiterungen/`, caching per mounted vault index `(root, serial, version)` and advancing
    /// incrementally via `VaultIndex::changes_since` when only non-plugin notes changed.
    fn cached_wasm_plugin_paths(&mut self, root: &str, idx: &VaultIndex) -> Vec<String> {
        let serial = idx.serial();
        let version = idx.version();
        if let Some(cache) = self.wasm_plugin_candidates.as_mut()
            && cache.vault_root == root
            && cache.index_serial == serial
        {
            if cache.index_version == version {
                return cache.paths.clone();
            }
            let changes = idx.changes_since(cache.index_version);
            if changes.complete
                && !changes
                    .notes
                    .iter()
                    .any(|p| is_wasm_plugin_folder(p.as_ref()))
            {
                cache.index_version = version;
                return cache.paths.clone();
            }
        }

        self.overlay_vault_scans += 1;
        let mut found = Vec::new();
        for path in idx.paths().iter() {
            let rel = path.as_ref();
            if !is_wasm_plugin_folder(rel) {
                continue;
            }
            let Some(note) = idx.note(rel) else {
                continue;
            };
            let content_arc = idx.content(rel);
            let content = content_arc.as_deref().unwrap_or("");
            if is_wasm_plugin_page(rel, note, content) {
                found.push(rel.to_string());
            }
        }
        self.wasm_plugin_candidates = Some(WasmPluginCandidatesCache {
            vault_root: root.to_string(),
            index_serial: serial,
            index_version: version,
            paths: found.clone(),
        });
        found
    }

    /// Collect the merged `ExtensionAppOverlayDto` from all enabled AND approved user WASM plugins
    /// in the active vault, layered with any host (Desktop Luau) overlay.
    #[allow(clippy::too_many_arguments)]
    pub fn collect_overlay(
        &mut self,
        fs: &dyn VaultFs,
        vault_root: Option<&str>,
        _vault: Option<&mut Vault>,
        index: Option<&VaultIndex>,
        enabled_map: &HashMap<String, bool>,
        lang: UiLanguage,
        dark: bool,
    ) -> ExtensionAppOverlayDto {
        self.collect_overlay_with_inspected(fs, vault_root, index, enabled_map, lang, dark)
            .0
    }

    /// Collect the merged `ExtensionAppOverlayDto` together with per-note approval/inspection
    /// results so `build_extensions_list` can reuse them without re-reading companion `.wasm`
    /// binaries.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn collect_overlay_with_inspected(
        &mut self,
        fs: &dyn VaultFs,
        vault_root: Option<&str>,
        index: Option<&VaultIndex>,
        enabled_map: &HashMap<String, bool>,
        lang: UiLanguage,
        dark: bool,
    ) -> (ExtensionAppOverlayDto, HashMap<String, InspectedWasmPlugin>) {
        let mut out = ExtensionAppOverlayDto {
            revision: self.revision,
            ..ExtensionAppOverlayDto::default()
        };
        let mut inspected: HashMap<String, InspectedWasmPlugin> = HashMap::new();

        if let (Some(root), Some(idx)) = (vault_root, index) {
            let candidate_paths = self.cached_wasm_plugin_paths(root, idx);
            for rel in &candidate_paths {
                let rel = rel.as_str();
                let ext_id = format!("wasm:{rel}");
                if !is_extension_enabled_for_vault(enabled_map, Some(root), &ext_id, Some(idx)) {
                    continue;
                }
                let ExtensionApproval::Approved(approved) =
                    verify_extension_approval(fs, root, rel, Some(idx))
                else {
                    inspected.insert(
                        rel.to_string(),
                        InspectedWasmPlugin {
                            trusted: false,
                            summary: None,
                        },
                    );
                    continue;
                };
                let Ok((wp, bytes, hash)) = approved.into_verified_wasm() else {
                    inspected.insert(
                        rel.to_string(),
                        InspectedWasmPlugin {
                            trusted: true,
                            summary: None,
                        },
                    );
                    continue;
                };
                let Ok(summary) = self.inspect_wasm_cached(
                    &ext_id,
                    &wp.title,
                    &hash,
                    &wp.permissions,
                    &bytes,
                    lang,
                ) else {
                    inspected.insert(
                        rel.to_string(),
                        InspectedWasmPlugin {
                            trusted: true,
                            summary: None,
                        },
                    );
                    continue;
                };
                inspected.insert(
                    rel.to_string(),
                    InspectedWasmPlugin {
                        trusted: true,
                        summary: Some(summary.clone()),
                    },
                );

                out.commands
                    .extend(palette_commands(&ext_id, &wp.title, &summary.commands));

                for view in &summary.views {
                    out.destinations.push(ExtensionDestinationDto {
                        extension: ext_id.clone(),
                        extension_title: one_line_label(&wp.title, &ext_id),
                        view_id: view.name.clone(),
                        label: one_line_label(&view.label, &wp.title),
                        icon: if view.icon.is_empty() {
                            "puzzle".to_string()
                        } else {
                            view.icon.clone()
                        },
                    });
                }

                for contrib in &summary.contributions {
                    out.contributions
                        .push(contribution_to_dto(&ext_id, &wp.title, contrib));
                }

                for theme_info in &summary.themes {
                    for (k, v) in theme_layer_css_variables(&theme_info.layer, dark) {
                        out.theme_var_owners.insert(k.clone(), ext_id.clone());
                        out.theme_vars.insert(k, v);
                    }
                }

                for rule in &summary.input_rules {
                    out.input_rules.push(ExtensionInputRuleDto {
                        extension: ext_id.clone(),
                        r#match: rule.match_text.clone(),
                        replace: rule.replace.clone(),
                        word: rule.word,
                    });
                }

                for style in &summary.tag_styles {
                    out.tag_styles.push(ExtensionTagStyleDto {
                        extension: ext_id.clone(),
                        tag: style.tag.clone(),
                        tint: style.tint.clone(),
                        fill: style.fill,
                        bar: style.bar,
                    });
                }

                for rep in &summary.view_replacements {
                    out.view_replacements
                        .retain(|existing| existing.builtin != rep.builtin);
                    out.view_replacements.push(ExtensionViewReplacementDto {
                        extension: ext_id.clone(),
                        extension_title: wp.title.clone(),
                        builtin: rep.builtin.clone(),
                        view: rep.view.clone(),
                    });
                }
            }
        }

        if let Some(host_ov) = &self.host_overlay {
            // What the VM told may be older than the switches and the files are now: an extension
            // switched off, or changed since it was approved, gives nothing until the VM followed.
            let runnable: HashSet<&str> = host_ov
                .contributions
                .iter()
                .map(|c| c.extension.as_str())
                .chain(host_ov.theme_var_owners.values().map(String::as_str))
                .chain(host_ov.input_rules.iter().map(|r| r.extension.as_str()))
                .chain(host_ov.tag_styles.iter().map(|s| s.extension.as_str()))
                .chain(
                    host_ov
                        .view_replacements
                        .iter()
                        .map(|r| r.extension.as_str()),
                )
                .chain(host_ov.destinations.iter().map(|d| d.extension.as_str()))
                .chain(host_ov.commands.iter().map(|c| c.extension.as_str()))
                .collect::<HashSet<&str>>()
                .into_iter()
                .filter(|ext| {
                    host_ov.live.iter().any(|id| id == ext)
                        || (is_extension_enabled_for_vault(enabled_map, vault_root, ext, index)
                            && (is_builtin_extension_id(ext)
                                || ext
                                    .strip_prefix("wasm:")
                                    .and_then(|rel| inspected.get(rel))
                                    .map(|entry| entry.trusted)
                                    .unwrap_or_else(|| {
                                        vault_root.is_some_and(|root| {
                                            is_extension_approved(fs, root, ext, index)
                                        })
                                    })))
                })
                .collect();
            let may_run = |ext: &str| runnable.contains(ext);

            out.contributions.extend(
                host_ov
                    .contributions
                    .iter()
                    .filter(|c| may_run(&c.extension))
                    .cloned(),
            );
            for (k, v) in &host_ov.theme_vars {
                let allowed = if let Some(owner) = host_ov.theme_var_owners.get(k) {
                    may_run(owner)
                } else {
                    let mut owners = host_ov
                        .contributions
                        .iter()
                        .map(|c| c.extension.as_str())
                        .chain(host_ov.input_rules.iter().map(|r| r.extension.as_str()))
                        .chain(host_ov.tag_styles.iter().map(|s| s.extension.as_str()))
                        .chain(
                            host_ov
                                .view_replacements
                                .iter()
                                .map(|r| r.extension.as_str()),
                        )
                        .chain(host_ov.destinations.iter().map(|d| d.extension.as_str()))
                        .peekable();
                    owners.peek().is_some() && owners.all(may_run)
                };
                if allowed {
                    if let Some(owner) = host_ov.theme_var_owners.get(k) {
                        out.theme_var_owners.insert(k.clone(), owner.clone());
                    }
                    out.theme_vars.insert(k.clone(), v.clone());
                }
            }
            out.input_rules.extend(
                host_ov
                    .input_rules
                    .iter()
                    .filter(|r| may_run(&r.extension))
                    .cloned(),
            );
            out.tag_styles.extend(
                host_ov
                    .tag_styles
                    .iter()
                    .filter(|s| may_run(&s.extension))
                    .cloned(),
            );
            for rep in &host_ov.view_replacements {
                if !matches!(rep.builtin.as_str(), "settings" | "extensions")
                    && may_run(&rep.extension)
                {
                    out.view_replacements
                        .retain(|existing| existing.builtin != rep.builtin);
                    out.view_replacements.push(rep.clone());
                }
            }
            out.destinations.extend(
                host_ov
                    .destinations
                    .iter()
                    .filter(|d| may_run(&d.extension))
                    .cloned(),
            );
            // (The built-ins' own commands are in `ExtensionSummary::commands`.)
            out.commands.extend(
                host_ov
                    .commands
                    .iter()
                    .filter(|c| !is_builtin_extension_id(&c.extension) && may_run(&c.extension))
                    .cloned(),
            );
            out.live.clone_from(&host_ov.live);
            out.replaced.clone_from(&host_ov.replaced);
        }

        (out, inspected)
    }

    /// Execute a real compiled WASM plugin's `view` (and optional `action`) over the open vault,
    /// returning the rendered `ExtNodeDto` JSON tree + any vault writes performed.
    ///
    /// Works identically for built-in embedded WASM plugins (`silownia`, `nawyki`, `fiszki`,
    /// `asystent`) AND approved+enabled user `wasm:<rel_path>` plugins on BOTH Desktop and Browser
    /// WASM!
    #[allow(clippy::too_many_arguments)]
    pub fn render_wasm_view(
        &mut self,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn Clock>,
        time_zone: TimeZone,
        vault_root: &str,
        vault: &mut Vault,
        index: &mut VaultIndex,
        enabled_map: &HashMap<String, bool>,
        params: &ExtensionSandboxRenderViewParams,
        lang: UiLanguage,
    ) -> Option<(ExtensionSandboxRenderViewResult, bool)> {
        let raw_id = params.extension_id.trim();
        let cid = canonical_extension_id(raw_id);
        let lang_code = lang_code_of(lang);

        // Resolve either a built-in WASM binary or an approved user `wasm:<path>` plugin note.
        let (resolved_id, display_title, hash, permissions, wasm_bytes, bundled_data) =
            if let Some(wp) = builtin_wasm_plugin(cid) {
                if !is_extension_enabled_for_vault(enabled_map, Some(vault_root), cid, Some(index))
                {
                    return None;
                }
                let h = builtin_module_hash(cid, &wp);
                let title = builtin_extension_title(cid, lang);
                let data = if wp.data.is_empty() {
                    builtin_extension(cid).data
                } else {
                    wp.data
                };
                let mut perms = wp.permissions;
                if !perms.iter().any(|p| p == "app") {
                    perms.push("app".to_string());
                }
                (cid.to_string(), title, h, perms, wp.bytes, data)
            } else {
                let rel_path = raw_id.strip_prefix("wasm:")?;
                let full_id = format!("wasm:{rel_path}");
                if !is_extension_enabled_for_vault(
                    enabled_map,
                    Some(vault_root),
                    &full_id,
                    Some(index),
                ) {
                    return None;
                }
                let approved =
                    match verify_extension_approval(fs.as_ref(), vault_root, rel_path, Some(index))
                    {
                        ExtensionApproval::Approved(approved) => approved,
                        ExtensionApproval::NotApproved => {
                            let msg = match lang {
                                UiLanguage::Pl => {
                                    "Wtyczka wymaga zatwierdzenia przed uruchomieniem.".to_string()
                                }
                                UiLanguage::De => {
                                    "Plugin muss vor der Ausführung genehmigt werden.".to_string()
                                }
                                UiLanguage::En => {
                                    "Plugin requires approval before running.".to_string()
                                }
                            };
                            return Some((
                                ExtensionSandboxRenderViewResult {
                                    ok: false,
                                    extension_id: full_id,
                                    view_id: params
                                        .view_id
                                        .clone()
                                        .unwrap_or_else(|| "main".to_string()),
                                    title: rel_path.to_string(),
                                    runtime: "wasm".to_string(),
                                    root: json!({
                                        "type": "alert",
                                        "title": rel_path,
                                        "text": msg,
                                        "tone": "warning"
                                    }),
                                    logs: Vec::new(),
                                    duration_ms: 0,
                                    message: Some(msg.clone()),
                                    error: Some(msg),
                                    question: None,
                                },
                                false,
                            ));
                        }
                        ExtensionApproval::Blocked(err) => {
                            return Some((
                                error_view_result(
                                    &full_id,
                                    params.view_id.as_deref(),
                                    rel_path,
                                    err,
                                ),
                                false,
                            ));
                        }
                    };
                let (wp, bytes, h) = match approved.into_verified_wasm() {
                    Ok(verified) => verified,
                    Err(err) => {
                        return Some((
                            error_view_result(&full_id, params.view_id.as_deref(), rel_path, err),
                            false,
                        ));
                    }
                };
                (full_id, wp.title, h, wp.permissions, bytes, BTreeMap::new())
            };

        let module = match self.compile_or_cached(&resolved_id, &hash, &wasm_bytes) {
            Ok(m) => m,
            Err(err) => {
                return Some((
                    error_view_result(&resolved_id, params.view_id.as_deref(), &display_title, err),
                    false,
                ));
            }
        };

        let now_local = clock.now_local();
        // The plugin's host writes the open notebook's own history and store.
        let state_dir = vault.device_state_path().to_string();
        let mut host_vault = Vault::new(
            vault_root,
            &state_dir,
            Arc::clone(&fs),
            Arc::new(OverlayVaultClock {
                clock: Arc::clone(&clock),
                time_zone,
            }),
        );
        if let Err(err) = host_vault.open() {
            return Some((
                error_view_result(
                    &resolved_id,
                    params.view_id.as_deref(),
                    &display_title,
                    err.to_string(),
                ),
                false,
            ));
        }
        let host_index = build_index(&mut host_vault);
        let requested_action = params
            .action
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty());
        let has_write_permission = permissions.iter().any(|p| p == "write");
        let allow_writes = requested_action.is_some() && has_write_permission;

        let rc_vault = Rc::new(RefCell::new(host_vault));
        let rc_index = Rc::new(RefCell::new(host_index));
        let options = HostOptions {
            now: Some(Rc::new(move || now_local)),
            language: lang_code.to_string(),
            ui_language: lang_code.to_string(),
            dry_run: !allow_writes,
            update_index: true,
            ..HostOptions::default()
        };
        let host = Rc::new(RefCell::new(NotebookHost::new(
            Rc::clone(&rc_vault),
            Rc::clone(&rc_index),
            options,
        )));
        let logs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let written_paths: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        {
            let logs_ref = logs.clone();
            let written_ref = written_paths.clone();
            let app_lang = lang_code.to_string();
            let mut host_mut = host.borrow_mut();
            host_mut.on_log = Some(Box::new(move |_, msg| {
                logs_ref.borrow_mut().push(msg.to_string());
            }));
            host_mut.on_written = Some(Box::new(move |_, path| {
                written_ref.borrow_mut().push(path.to_string());
            }));
            // Provide a non-failing read-only app bridge when `dry_run == false` so plugins
            // invoking `brulion.app.state()` / `commands()` during an action do not error out.
            if allow_writes {
                host_mut.on_app = Some(Box::new(move |_, operation, _args| match operation {
                    "state" => {
                        let mut state = VariantMap::new();
                        state.insert("view".into(), Variant::String(String::new()));
                        state.insert("route".into(), Variant::Map(VariantMap::new()));
                        state.insert("platform".into(), Variant::String("app".to_string()));
                        state.insert("touch".into(), Variant::Bool(false));
                        state.insert("narrow".into(), Variant::Bool(false));
                        state.insert("dark".into(), Variant::Bool(false));
                        state.insert("width".into(), Variant::Int(0));
                        state.insert("height".into(), Variant::Int(0));
                        state.insert("sidePanel".into(), Variant::Bool(false));
                        state.insert("language".into(), Variant::String(app_lang.clone()));
                        state.insert("version".into(), Variant::String(String::new()));
                        Ok(Variant::Map(state))
                    }
                    "commands" | "settings" => Ok(Variant::List(Vec::new())),
                    _ => Ok(Variant::Null),
                }));
            }
        }

        let engine = WasmEngine::new();
        if let Err(err) = engine.start_with_engine(
            self.wasmi_engine.clone(),
            host.clone(),
            WasmLimits::default(),
        ) {
            return Some((
                error_view_result(&resolved_id, params.view_id.as_deref(), &display_title, err),
                false,
            ));
        }

        let mut plugin = WasmPlugin::new(&resolved_id, Vec::new()).permissions(permissions);
        plugin.name = display_title.clone();
        plugin.data = bundled_data;
        let loaded = engine.load_compiled(&plugin, module);
        if !loaded.ok() {
            return Some((
                error_view_result(
                    &resolved_id,
                    params.view_id.as_deref(),
                    &display_title,
                    loaded.error,
                ),
                false,
            ));
        }

        let declared_views = engine.views();
        let requested_view = params
            .view_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty() && *v != "main");
        let chosen_view = requested_view
            .and_then(|req| {
                declared_views
                    .iter()
                    .find(|v| v.name == req)
                    .map(|v| v.name.clone())
            })
            .or_else(|| declared_views.first().map(|v| v.name.clone()))
            .unwrap_or_else(|| "main".to_string());

        let mut payload_map = json_to_variant_map_opt(params.payload.as_ref());
        let mut action_message = String::new();
        let mut action_error: Option<String> = None;

        if let Some(action_id) = requested_action {
            let act_res = engine.act(&resolved_id, &chosen_view, action_id, &payload_map);
            if !act_res.ok() {
                action_error = Some(if act_res.error.is_empty() {
                    format!("Action '{action_id}' failed ({})", act_res.status.name())
                } else {
                    act_res.error
                });
            } else if let Variant::String(s) = &act_res.value
                && !s.is_empty()
            {
                action_message = s.clone();
            }
            payload_map.clear();
        }

        let render_res = engine.render(&resolved_id, &chosen_view, &payload_map);

        // Sync vault mutations produced by an authorized action into the active Vault & Index.
        // Pure read-only renders (`!allow_writes`) NEVER mutate the vault.
        let mut mutated = false;
        if allow_writes {
            let mut seen = std::collections::HashSet::new();
            for path in written_paths.borrow().iter() {
                if !seen.insert(path.clone()) {
                    continue;
                }
                if let Some(after) = rc_vault.borrow_mut().read_text(path)
                    && vault.write_text(path, &after, ChangeSource::User)
                {
                    mutated = true;
                }
            }
            if mutated {
                sync_vault_events(vault, index);
            }
        }

        let captured_logs = logs.borrow().clone();
        if !render_res.ok() {
            let err_text = if render_res.error.is_empty() {
                format!("Render failed ({})", render_res.status.name())
            } else {
                render_res.error
            };
            return Some((
                ExtensionSandboxRenderViewResult {
                    ok: false,
                    extension_id: resolved_id,
                    view_id: chosen_view,
                    title: display_title,
                    runtime: "wasm".to_string(),
                    root: json!({
                        "type": "alert",
                        "title": "Error",
                        "text": err_text,
                        "tone": "danger"
                    }),
                    logs: captured_logs,
                    duration_ms: 1,
                    message: Some(err_text.clone()),
                    error: Some(err_text),
                    question: None,
                },
                mutated,
            ));
        }

        let root_json = match &render_res.value {
            Variant::Map(map) => {
                let lines = viewtree::parse_view(map);
                if lines.is_empty() {
                    variant_to_json(&render_res.value)
                } else {
                    view_lines_to_json(&lines)
                }
            }
            other => json!({
                "type": "text",
                "text": other.to_qstring(),
                "icon": "",
                "tone": "",
                "muted": false
            }),
        };

        Some((
            ExtensionSandboxRenderViewResult {
                ok: action_error.is_none(),
                extension_id: resolved_id,
                view_id: chosen_view,
                title: display_title,
                runtime: "wasm".to_string(),
                root: root_json,
                logs: captured_logs,
                duration_ms: 1,
                message: (!action_message.is_empty()).then_some(action_message),
                error: action_error,
                question: None,
            },
            mutated,
        ))
    }
}

/// The commands of a WASM plugin the lists offer, from what the plugin registers.
pub fn summary_commands_to_refs(summary: &WasmInspectSummary) -> Vec<ExtensionCommandRef> {
    summary
        .commands
        .iter()
        .filter(|c| c.is_offered())
        .take(MAX_PALETTE_COMMANDS)
        .map(|c| ExtensionCommandRef {
            id: c.name.clone(),
            title: one_line_label(&c.label, &c.name),
            description: None,
        })
        .collect()
}

fn palette_command_ref(command: &ExtensionPaletteCommandDto) -> ExtensionCommandRef {
    ExtensionCommandRef {
        id: command.command_id.clone(),
        title: command.label.clone(),
        description: None,
    }
}

pub fn summary_views_to_refs(summary: &WasmInspectSummary) -> Vec<ExtensionViewRef> {
    summary
        .views
        .iter()
        .map(|v| ExtensionViewRef {
            id: v.name.clone(),
            title: if v.label.is_empty() {
                v.name.clone()
            } else {
                v.label.clone()
            },
            icon: (!v.icon.is_empty()).then(|| v.icon.clone()),
        })
        .collect()
}

pub(crate) fn lang_code_of(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

fn contribution_to_dto(
    ext_id: &str,
    ext_title: &str,
    c: &Contribution,
) -> ExtensionContributionDto {
    let (action_kind, target) = if !c.command.is_empty() {
        (Some("command".to_string()), Some(c.command.clone()))
    } else if !c.view.is_empty() {
        (Some("view".to_string()), Some(c.view.clone()))
    } else if !c.page.is_empty() {
        (Some("page".to_string()), Some(c.page.clone()))
    } else if !c.run.is_empty() {
        (Some("run".to_string()), Some(c.run.clone()))
    } else if !c.insert.is_empty() {
        (Some("insert".to_string()), Some(c.insert.clone()))
    } else {
        (None, None)
    };
    ExtensionContributionDto {
        extension: ext_id.to_string(),
        extension_title: ext_title.to_string(),
        id: c.id.clone(),
        slot: c.slot.clone(),
        label: c.label.clone(),
        icon: if c.icon.is_empty() {
            "puzzle".to_string()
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

fn error_view_result(
    ext_id: &str,
    view_id: Option<&str>,
    title: &str,
    err: String,
) -> ExtensionSandboxRenderViewResult {
    ExtensionSandboxRenderViewResult {
        ok: false,
        extension_id: ext_id.to_string(),
        view_id: view_id.unwrap_or("main").to_string(),
        title: title.to_string(),
        runtime: "wasm".to_string(),
        root: json!({
            "type": "alert",
            "title": title,
            "text": err,
            "tone": "danger"
        }),
        logs: Vec::new(),
        duration_ms: 0,
        message: Some(err.clone()),
        error: Some(err),
        question: None,
    }
}

fn json_to_variant_map_opt(val: Option<&JsonValue>) -> VariantMap {
    match val {
        Some(v) => brulion_wasm_plugins::json_to_variant_map(v).unwrap_or_default(),
        None => VariantMap::new(),
    }
}

fn variant_map_json(map: &VariantMap) -> JsonValue {
    let mut obj = serde_json::Map::with_capacity(map.len());
    for (k, v) in map {
        obj.insert(k.clone(), variant_to_json(v));
    }
    JsonValue::Object(obj)
}

// ---- Shared `viewtree::Line` -> `ExtNodeDto` JSON serializer -----------------------------------

fn convert_menu_item_json(item: &MenuItem) -> JsonValue {
    let target = match &item.target {
        Target::Action(action) => json!({
            "kind": "action",
            "actionId": action.name,
            "payload": variant_map_json(&action.args),
        }),
        Target::View(open) => json!({
            "kind": "view",
            "viewId": open.view,
            "params": variant_map_json(&open.params),
        }),
        Target::Command(cmd) => json!({
            "kind": "command",
            "commandId": cmd.command,
        }),
        Target::Page(page) => json!({
            "kind": "page",
            "page": page.page,
            "line": page.line,
        }),
        Target::Journal(journal) => json!({
            "kind": "journal",
            "date": journal.date,
        }),
    };
    json!({
        "label": item.label,
        "icon": viewtree::menu_icon(item),
        "target": target,
    })
}

fn convert_control_json(control: &Control) -> JsonValue {
    match control {
        Control::Check(c) => json!({
            "type": "checkbox",
            "label": c.label,
            "checked": c.state == CheckState::Done,
            "state": check_state_name(c.state),
            "actionId": c.action.name,
            "payload": variant_map_json(&c.action.args),
            "menu": c.menu.iter().map(convert_menu_item_json).collect::<Vec<_>>(),
        }),
        Control::Stepper(s) => json!({
            "type": "stepper",
            "value": s.value,
            "step": s.step,
            "unit": s.unit,
            "actionId": s.action.name,
            "payload": variant_map_json(&s.action.args),
        }),
        Control::Text(t) => json!({
            "type": "text",
            "text": t.text,
            "icon": t.icon,
            "tone": tone_name(t.tone),
            "muted": t.muted,
        }),
        Control::Link(l) => json!({
            "type": "link",
            "label": if l.label.is_empty() { &l.target.page } else { &l.label },
            "page": l.target.page,
            "line": l.target.line,
        }),
        Control::Button(b) => json!({
            "type": "button",
            "label": b.label,
            "actionId": b.action.name,
            "payload": variant_map_json(&b.action.args),
            "primary": b.look.primary,
            "tone": tone_name(b.look.tone),
            "icon": b.look.icon,
            "hint": b.look.hint,
            "key": b.look.key,
        }),
        Control::Open(o) => json!({
            "type": "openView",
            "label": o.label,
            "viewId": o.target.view,
            "params": variant_map_json(&o.target.params),
            "primary": o.look.primary,
            "tone": tone_name(o.look.tone),
            "icon": o.look.icon,
            "styled": o.styled,
        }),
        Control::Run(r) => json!({
            "type": "runCommand",
            "label": r.label,
            "commandId": r.target.command,
            "icon": r.icon,
        }),
        Control::MenuButton(m) => json!({
            "type": "menu",
            "label": m.label,
            "items": m.items.iter().map(convert_menu_item_json).collect::<Vec<_>>(),
        }),
        Control::Input(i) => json!({
            "type": "input",
            "label": i.label,
            "value": i.value,
            "placeholder": i.placeholder,
            "submit": i.submit,
            "multiline": i.multiline,
            "keep": i.keep,
            "actionId": i.action.name,
            "payload": variant_map_json(&i.action.args),
        }),
        Control::Select(s) => json!({
            "type": "select",
            "label": s.label,
            "selected": s.selected,
            "options": s.options.iter().map(|o| json!({
                "label": o.label,
                "value": variant_to_json(&o.value),
            })).collect::<Vec<_>>(),
            "actionId": s.action.name,
            "payload": variant_map_json(&s.action.args),
        }),
        Control::Slider(s) => json!({
            "type": "slider",
            "label": s.label,
            "value": s.value,
            "min": s.min,
            "max": s.max,
            "step": s.step,
            "unit": s.unit,
            "actionId": s.action.name,
            "payload": variant_map_json(&s.action.args),
        }),
        Control::DateField(d) => json!({
            "type": "date",
            "label": d.label,
            "value": d.value,
            "actionId": d.action.name,
            "payload": variant_map_json(&d.action.args),
        }),
        Control::Toggle(t) => json!({
            "type": "toggle",
            "label": t.label,
            "on": t.on,
            "actionId": t.action.name,
            "payload": variant_map_json(&t.action.args),
        }),
        Control::Progress(p) => json!({
            "type": "progress",
            "label": p.label,
            "value": p.value,
            "max": p.max,
            "tone": tone_name(p.tone),
        }),
    }
}

fn convert_single_line_json(content: &LineContent) -> JsonValue {
    match content {
        LineContent::Heading(h) => json!({ "type": "heading", "text": h.text, "level": 2 }),
        LineContent::Text(t) => json!({
            "type": "text",
            "text": t.text,
            "icon": t.icon,
            "tone": tone_name(t.tone),
            "muted": t.muted,
        }),
        LineContent::Empty(e) => json!({
            "type": "empty",
            "title": e.title,
            "text": e.text,
            "icon": e.icon,
        }),
        LineContent::Markdown(m) => json!({
            "type": "markdown",
            "text": m.text,
            "size": match m.size {
                TextSize::Normal => "normal",
                TextSize::Large => "large",
                TextSize::Small => "small",
            },
            "center": m.center,
            "muted": m.muted,
        }),
        LineContent::Stats(s) => json!({
            "type": "stats",
            "items": s.items.iter().map(|st| json!({
                "label": st.label,
                "value": st.value,
                "tone": tone_name(st.tone),
            })).collect::<Vec<_>>(),
        }),
        LineContent::Divider(_) => json!({ "type": "divider" }),
        LineContent::Link(l) => json!({
            "type": "link",
            "label": if l.label.is_empty() { &l.target.page } else { &l.label },
            "page": l.target.page,
            "line": l.target.line,
        }),
        LineContent::Button(b) => json!({
            "type": "button",
            "label": b.label,
            "actionId": b.action.name,
            "payload": variant_map_json(&b.action.args),
            "primary": b.look.primary,
            "tone": tone_name(b.look.tone),
            "icon": b.look.icon,
            "hint": b.look.hint,
            "key": b.look.key,
        }),
        LineContent::Open(o) => json!({
            "type": "openView",
            "label": o.label,
            "viewId": o.target.view,
            "params": variant_map_json(&o.target.params),
            "primary": o.look.primary,
            "tone": tone_name(o.look.tone),
            "icon": o.look.icon,
            "styled": o.styled,
        }),
        LineContent::Run(r) => json!({
            "type": "runCommand",
            "label": r.label,
            "commandId": r.target.command,
            "icon": r.icon,
        }),
        LineContent::MenuButton(m) => json!({
            "type": "menu",
            "label": m.label,
            "items": m.items.iter().map(convert_menu_item_json).collect::<Vec<_>>(),
        }),
        LineContent::Row(r) => json!({
            "type": "row",
            "bare": r.bare,
            "children": r.controls.iter().map(convert_control_json).collect::<Vec<_>>(),
        }),
        LineContent::Month(m) => json!({
            "type": "month",
            "month": m.month,
            "label": m.label,
            "days": m.days.iter().map(|d| json!({
                "date": d.date,
                "day": d.day,
                "state": day_state_name(d.state),
                "actionId": d.action.as_ref().map(|a| &a.name),
                "payload": d.action.as_ref().map(|a| variant_map_json(&a.args)),
                "menu": d.menu.iter().map(convert_menu_item_json).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
        LineContent::Chart(c) => json!({
            "type": "chart",
            "kind": match c.kind { ChartKind::Line => "line", ChartKind::Bar => "bar" },
            "title": c.title,
            "labels": c.labels,
            "series": c.series.iter().map(|s| json!({
                "name": s.name,
                "values": s.values,
            })).collect::<Vec<_>>(),
        }),
        LineContent::Pictures(p) => json!({
            "type": "pictures",
            "label": p.label,
            "items": p.items.iter().map(|pic| json!({
                "src": pic.src,
                "alt": pic.alt,
                "caption": pic.caption,
                "web": pic.web,
                "host": pic.host,
            })).collect::<Vec<_>>(),
        }),
        LineContent::Header(h) => json!({
            "type": "header",
            "title": h.title,
            "text": h.text,
            "button": h.button.as_ref().map(convert_control_json),
        }),
        LineContent::Tabs(t) => json!({
            "type": "tabs",
            "label": t.label,
            "selected": t.selected,
            "items": t.items.iter().map(|item| json!({
                "label": item.label,
                "icon": item.icon,
                "viewId": item.target.view,
                "params": variant_map_json(&item.target.params),
                "selected": item.selected,
            })).collect::<Vec<_>>(),
        }),
        LineContent::Timer(t) => json!({
            "type": "timer",
            "stopLabel": t.stop,
        }),
        LineContent::Pager(p) => json!({
            "type": "pager",
            "title": p.title,
            "previous": p.previous.as_ref().map(|s| json!({
                "label": s.label,
                "viewId": s.target.view,
                "params": variant_map_json(&s.target.params),
            })),
            "next": p.next.as_ref().map(|s| json!({
                "label": s.label,
                "viewId": s.target.view,
                "params": variant_map_json(&s.target.params),
            })),
            "reset": p.reset.as_ref().map(|s| json!({
                "label": s.label,
                "viewId": s.target.view,
                "params": variant_map_json(&s.target.params),
            })),
        }),
        LineContent::TableHead(_)
        | LineContent::TableRow(_)
        | LineContent::HeatmapHead(_)
        | LineContent::HeatmapRow(_) => json!({ "type": "divider" }),
    }
}

fn convert_lines_slice_json(lines: &[&LineContent]) -> Vec<JsonValue> {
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
                out.push(json!({
                    "type": "table",
                    "columns": head.cells,
                    "rows": rows,
                }));
            }
            LineContent::TableRow(row) => {
                out.push(json!({
                    "type": "table",
                    "columns": Vec::<String>::new(),
                    "rows": vec![row.cells.clone()],
                }));
                idx += 1;
            }
            LineContent::HeatmapHead(head) => {
                let mut rows = Vec::new();
                idx += 1;
                while idx < lines.len()
                    && let LineContent::HeatmapRow(row) = lines[idx]
                {
                    rows.push(json!({
                        "label": row.label,
                        "note": row.note,
                        "cells": row.cells.iter().map(|c| json!({
                            "level": c.level,
                            "text": c.text,
                        })).collect::<Vec<_>>(),
                    }));
                    idx += 1;
                }
                out.push(json!({
                    "type": "heatmap",
                    "label": head.label,
                    "columns": head.columns,
                    "rows": rows,
                    "notes": head.notes,
                }));
            }
            LineContent::HeatmapRow(row) => {
                out.push(json!({
                    "type": "heatmap",
                    "label": "",
                    "columns": Vec::<String>::new(),
                    "rows": vec![json!({
                        "label": row.label,
                        "note": row.note,
                        "cells": row.cells.iter().map(|c| json!({
                            "level": c.level,
                            "text": c.text,
                        })).collect::<Vec<_>>(),
                    })],
                    "notes": row.notes,
                }));
                idx += 1;
            }
            other => {
                out.push(convert_single_line_json(other));
                idx += 1;
            }
        }
    }
    out
}

/// Convert a parsed `viewtree::Line` slice into a `stack` `ExtNodeDto` JSON value matching
/// `web/src/shell/ExtensionViewRenderer.tsx`.
pub fn view_lines_to_json(lines: &[Line]) -> JsonValue {
    let mut children: Vec<JsonValue> = Vec::new();
    let mut plain_run: Vec<&LineContent> = Vec::new();
    let mut card_run: Vec<&LineContent> = Vec::new();

    let flush_plain = |run: &mut Vec<&LineContent>, out: &mut Vec<JsonValue>| {
        if !run.is_empty() {
            out.extend(convert_lines_slice_json(run));
            run.clear();
        }
    };
    let flush_card = |run: &mut Vec<&LineContent>, out: &mut Vec<JsonValue>| {
        if !run.is_empty() {
            out.push(json!({
                "type": "card",
                "children": convert_lines_slice_json(run),
            }));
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
                let inner = convert_lines_slice_json(std::slice::from_ref(&content_ref));
                children.push(json!({
                    "type": "card",
                    "children": inner,
                }));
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

    json!({
        "type": "stack",
        "children": children,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_host::testing::FixedClock;
    use brulion_vault::MemFs;
    use jiff::civil;

    #[test]
    fn render_wasm_view_allows_writes_on_action_and_blocks_writes_on_read_only_render() {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault/journals");
        fs.write_file(
            "/vault/Nawyki.md",
            "- nawyk:: Spacer\n  harmonogram:: codziennie\n".as_bytes(),
            None,
        );
        fs.write_file("/vault/journals/2026-12-13.md", b"- Start dnia\n", None);

        let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(
            civil::date(2026, 12, 13).at(10, 0, 0, 0),
            1_797_156_000_000,
        ));
        let tz = TimeZone::UTC;
        let mut vault = Vault::new(
            "/vault",
            "/vault/.brulion/state",
            Arc::clone(&fs) as Arc<dyn VaultFs>,
            Arc::new(OverlayVaultClock {
                clock: Arc::clone(&clock),
                time_zone: tz.clone(),
            }),
        );
        vault.open().expect("open vault");
        let mut index = build_index(&mut vault);

        let mut runtime = ExtensionRuntimeState::new();
        let enabled = HashMap::new();

        // 1. Read-only render (`action: None`) MUST NOT mutate the vault.
        let (read_res, read_mutated) = runtime
            .render_wasm_view(
                Arc::clone(&fs) as Arc<dyn VaultFs>,
                Arc::clone(&clock),
                tz.clone(),
                "/vault",
                &mut vault,
                &mut index,
                &enabled,
                &ExtensionSandboxRenderViewParams {
                    extension_id: "nawyki".to_string(),
                    view_id: Some("month".to_string()),
                    action: None,
                    payload: None,
                },
                UiLanguage::Pl,
            )
            .expect("nawyki render");
        assert!(read_res.ok, "render failed: {:?}", read_res.error);
        assert!(!read_mutated, "read-only render must not mutate vault");

        // 2. Action `set` on `nawyki` (which has `write` permission) runs with `dry_run: false`,
        // persists the habit check into the journal, and immediately refreshes rendered output.
        let (act_res, act_mutated) = runtime
            .render_wasm_view(
                Arc::clone(&fs) as Arc<dyn VaultFs>,
                Arc::clone(&clock),
                tz,
                "/vault",
                &mut vault,
                &mut index,
                &enabled,
                &ExtensionSandboxRenderViewParams {
                    extension_id: "nawyki".to_string(),
                    view_id: Some("month".to_string()),
                    action: Some("set".to_string()),
                    payload: Some(json!({
                        "name": "Spacer",
                        "date": "2026-12-13",
                        "state": "done"
                    })),
                },
                UiLanguage::Pl,
            )
            .expect("nawyki action");
        assert!(act_res.ok, "action render failed: {:?}", act_res.error);
        assert!(
            act_mutated,
            "action with write permission must persist to vault"
        );
        let journal = vault
            .read_text("journals/2026-12-13.md")
            .expect("journal readable");
        assert!(
            journal.contains("Spacer"),
            "expected habit check written to journal, got: {journal}"
        );
    }

    #[test]
    fn builtin_extension_views_matches_live_wasm_manifests_across_languages() {
        use crate::ext_registry::builtin_extension_views;
        use brulion_extensions::builtin::builtin_extensions;

        let mut runtime = ExtensionRuntimeState::new();
        for lang in [UiLanguage::En, UiLanguage::Pl, UiLanguage::De] {
            for builtin in builtin_extensions() {
                let id = builtin.extension.id;
                let expected = runtime
                    .inspect_builtin_wasm(&id, lang)
                    .as_ref()
                    .map(summary_views_to_refs)
                    .filter(|v| !v.is_empty());
                let actual = builtin_extension_views(&id, lang);
                assert_eq!(
                    actual, expected,
                    "static builtin_extension_views drifted from live WASM manifest for `{id}` ({lang:?})"
                );
            }
        }
    }
}
