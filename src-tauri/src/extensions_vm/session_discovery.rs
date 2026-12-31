//! Extension discovery, approval verification, loading/unloading, and host overlay collection.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};

use brulion_app_shell::{
    ExtensionAppOverlayDto, ExtensionDestinationDto, ExtensionInputRuleDto, ExtensionTagStyleDto,
    ExtensionViewReplacementDto, PluginEffectDto, RuntimePluginInspectDto, one_line_label,
    palette_commands,
};
use brulion_extensions::builtin::{builtin_extensions, builtin_for};
use brulion_extensions::pageextension::{
    PageExtension, extension_code, extension_id, is_extension_page, read_page_extension,
};
use brulion_extensions::{CallResult, Extension, Status, Variant};
use brulion_util::paths as vault_paths;
use brulion_wasm_plugins::{
    MAX_WASM_BYTES, PluginEffectKind, RuntimePluginInspect, WasmPayloadSource, WasmPlugin,
    builtin_wasm_plugin, is_wasm_plugin_page, read_wasm_plugin_page, wasm_plugin_hash,
};

use super::convert::{builtin_description, builtin_name};
use super::policy::{
    EXT_APPROVALS_REL, EXT_OVERRIDE_DIR_REL, WasmCodeApproval, builtin_enabled, index_vault_files,
    is_property_extension_page, is_text_and_companion_approved, is_text_approved, parse_approvals,
    parse_luau_file_description, parse_luau_file_permissions, read_policy_file, source_fingerprint,
    strip_bom, vault_code_enabled,
};
use super::session::{
    Candidate, ExtCode, LoadInputs, LoadedExtensionMeta, LoadedRecord, RunState, VmSession,
    live_key,
};
use super::worker::luau_contribution_to_dto;
use super::{CONSOLE_EXT_ID, EnabledMap};

impl VmSession {
    /// Reads the notebook's files again; `true` when a note was added, changed or removed.
    pub(super) fn sync_from_disk(&mut self) -> bool {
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
    pub(super) fn reload_device_state(&mut self) {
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
    pub(super) fn persist_device_state(&mut self) {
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
    pub(super) fn sync_and_refresh(&mut self) {
        self.follow(None);
    }

    /// Takes the switches of this request; an extension switched off is unloaded right away.
    #[cfg(test)]
    pub(super) fn set_enabled_map(&mut self, enabled_map: &EnabledMap) {
        self.follow(Some(enabled_map));
    }

    /// Brings the session up to this request: the files on disk and, when the request has
    /// them, the switches — then loads and unloads, once, what changed with either.
    pub(super) fn follow(&mut self, enabled_map: Option<&EnabledMap>) {
        self.reload_device_state();
        let changed = self.sync_from_disk();
        self.follow_loaded(enabled_map, changed);
    }

    /// The part of [`Self::follow`] after the files: what they and the switches change of the
    /// extensions that run.
    pub(super) fn follow_loaded(&mut self, enabled_map: Option<&EnabledMap>, mut changed: bool) {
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
    pub(super) fn read_load_inputs(&self) -> LoadInputs {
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
    pub(super) fn refresh_extensions(&mut self, notes_changed: bool) {
        let inputs = self.read_load_inputs();
        if !notes_changed && self.inputs.as_ref() == Some(&inputs) {
            return;
        }
        let candidates = self.discover(&inputs);
        self.apply_candidates(candidates);
        self.inputs = Some(inputs);
    }

    /// The whole file at `path` when it is the version approved on this device.
    pub(super) fn approved_text(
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
    pub(super) fn wasm_note_code_state(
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
    pub(super) fn note_code_state(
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
    pub(super) fn discover(&self, inputs: &LoadInputs) -> Vec<Candidate> {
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
            let existing_idx = out.iter().position(|c| c.meta.is_named(&spec.id));
            let target_id = existing_idx
                .map(|i| out[i].meta.id.clone())
                .unwrap_or_else(|| spec.id.clone());
            let (code, key) = if let Some(bytes) = &spec.wasm_bytes {
                let plugin = WasmPlugin::new(target_id.clone(), bytes.clone())
                    .named(spec.title.clone())
                    .permissions(spec.permissions.clone())
                    .ephemeral(true);
                let hash = wasm_plugin_hash(bytes, &spec.permissions);
                (ExtCode::Wasm(Box::new(plugin)), format!("live-wasm:{hash}"))
            } else {
                let ext = Extension::new(target_id, spec.source.clone())
                    .permissions(spec.permissions.clone())
                    .named(spec.title.clone());
                let key = live_key(&spec.source, &spec.permissions);
                (ExtCode::Luau(Box::new(ext)), key)
            };
            if let Some(idx) = existing_idx {
                let existing = &mut out[idx];
                existing.meta.live = Some((spec.id.clone(), spec.who.clone()));
                existing.meta.runs_as = None;
                existing.meta.name = spec.title.clone();
                existing.meta.permissions = spec.permissions.clone();
                existing.meta.state = RunState::Running;
                existing.meta.errors.clear();
                existing.code = Some(code);
                existing.key = key;
            } else {
                out.push(Candidate {
                    meta: LoadedExtensionMeta {
                        id: spec.id.clone(),
                        name: spec.title.clone(),
                        description: if spec.wasm_bytes.is_some() {
                            "Live WASM plugin (IPC)".to_owned()
                        } else {
                            "Live extension (IPC)".to_owned()
                        },
                        builtin: false,
                        permissions: spec.permissions.clone(),
                        path: None,
                        errors: Vec::new(),
                        alias: String::new(),
                        state: RunState::Running,
                        runs_as: None,
                        live: Some((spec.id.clone(), spec.who.clone())),
                    },
                    code: Some(code),
                    key,
                });
            }
        }
        out
    }

    /// Drops `id` from the engines and forgets what was kept for it.
    pub(super) fn unload_extension(&mut self, id: &str) {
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
    pub(super) fn load_code(&mut self, name: &str, code: ExtCode, key: String) -> LoadedRecord {
        let (result, permissions) = match code {
            ExtCode::Luau(ext) => (self.engine.load(&ext), ext.permissions),
            ExtCode::Wasm(plugin) => (self.wasm_engine.load(&plugin), plugin.permissions),
            ExtCode::Builtin(ext) => match builtin_wasm_plugin(&ext.id) {
                Some(mut plugin) => {
                    plugin.name = name.to_owned();
                    (self.wasm_engine.load(&plugin), plugin.permissions)
                }
                None => (
                    CallResult {
                        status: Status::NotFound,
                        value: Variant::Null,
                        error: format!("{name}: built-in WASM plugin '{}' is unavailable", ext.id),
                        call: 0,
                    },
                    ext.permissions,
                ),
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
    pub(super) fn apply_candidates(&mut self, candidates: Vec<Candidate>) {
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
    pub(super) fn collect_host_overlay(&self, dark: bool) -> ExtensionAppOverlayDto {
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

        // Surface live/loaded WASM plugins in `runtime_plugins` (used by `runtime.inspect` &
        // `plugin.docs.*`) and ensure live WASM plugins' commands/views/contributions reach the UI.
        let live_wasm_ids: Vec<String> = self
            .meta
            .iter()
            .filter(|m| m.live.is_some() && self.wasm_engine.is_loaded(&m.id))
            .map(|m| m.id.clone())
            .collect();
        for id in &live_wasm_ids {
            if !out.running.contains(id) {
                out.running.push(id.clone());
                out.commands.extend(palette_commands(
                    id,
                    &ext_title(id),
                    commands.iter().filter(|c| c.extension == *id),
                ));
            }
        }
        for view in self.wasm_engine.views() {
            if !live_wasm_ids.contains(&view.extension) {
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
        for c in self.wasm_engine.contributions("") {
            if !live_wasm_ids.contains(&c.extension) {
                continue;
            }
            let title = ext_title(&c.extension);
            out.contributions
                .push(luau_contribution_to_dto(&c.extension, &title, &c));
        }
        out.runtime_plugins = self
            .wasm_engine
            .inspect_runtime()
            .plugins
            .into_iter()
            .map(runtime_plugin_to_dto)
            .collect();

        out
    }
}

pub(super) fn effect_kind_wire(kind: PluginEffectKind) -> &'static str {
    match kind {
        PluginEffectKind::Command => "command",
        PluginEffectKind::View => "view",
        PluginEffectKind::Contribution => "contribution",
        PluginEffectKind::Decorator => "decorator",
        PluginEffectKind::ReplaceView => "replaceView",
        PluginEffectKind::InputRule => "inputRule",
        PluginEffectKind::TagStyle => "tagStyle",
        PluginEffectKind::Theme => "theme",
        PluginEffectKind::Hook => "hook",
        PluginEffectKind::Middleware => "middleware",
        PluginEffectKind::Macro => "macro",
        PluginEffectKind::Variable => "variable",
        PluginEffectKind::Toolset => "toolset",
        PluginEffectKind::Seam => "seam",
        PluginEffectKind::Timer => "timer",
    }
}

pub(super) fn runtime_plugin_to_dto(p: RuntimePluginInspect) -> RuntimePluginInspectDto {
    RuntimePluginInspectDto {
        id: p.id,
        name: p.name,
        version: p.version,
        generation: p.generation,
        abi_version: p.abi_version,
        ephemeral: p.ephemeral,
        source_lang: p.source_lang,
        declared_caps: p.declared_caps,
        permissions: p.permissions,
        requires: p.requires,
        missing_requires: p.missing_requires,
        status: p.status,
        error: p.error,
        effects: p
            .effects
            .into_iter()
            .map(|e| PluginEffectDto {
                plugin_id: e.plugin_id,
                generation: e.generation,
                kind: effect_kind_wire(e.kind).to_owned(),
                key: e.key,
            })
            .collect(),
        docs_topics: p.docs_topics,
        toolset_ids: p.toolset_ids,
        seam_keys: p.seam_keys,
        middleware: p.middleware,
    }
}
