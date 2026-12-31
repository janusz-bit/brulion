//! Interactive Luau console, live extension hot-reload, macros, and question suspension/resumption.

use std::time::Instant;

use brulion_app_shell::{
    ExtensionAppOverlayDto, PluginDocHeadingDto, PluginDocSummaryDto, PluginDocsListResult,
    PluginDocsReadResult, RuntimeInspectResult,
};
use brulion_crypto::{Base64Mode, decode_base64};
use brulion_extensions::{CallResult, Extension, Status, Variant, VariantExt, VariantMap, vtext};
use brulion_wasm_plugins::{
    ABI_VERSION_V1, ABI_VERSION_V2, MAX_WASM_BYTES, WASM_MAGIC, WasmEngine, WasmPlugin,
    wasm_plugin_hash,
};
use serde_json::Value as JsonValue;

use super::calls::{CallCapture, CallDone, CallOrigin, CallStep, GivenAnswers, OpenCall};
use super::convert::{
    builtin_name, elapsed_ms_since, format_variant_output, parse_question_field,
    serde_json_to_variant, variant_to_serde_json,
};
use super::dto::{
    ExtCommandResultDto, ExtConsoleResultDto, ExtMacroEvalResultDto, ExtSuspendedQuestionDto,
    LiveExtensionSnapshot, LiveLoadOutcome, LiveLoadResultDto, LiveReloadResultDto,
    LiveUnloadResultDto, parse_luau_error_line,
};
use super::session::{LiveOverride, LoadedRecord, VmSession, live_key};
use super::session_discovery::runtime_plugin_to_dto;
use super::worker::luau_contribution_to_dto;
use super::{CONSOLE_EXT_ID, CONSOLE_VM_LIMITS, DEFAULT_VM_LIMITS, EnabledMap};

impl VmSession {
    pub(super) fn eval_console(
        &mut self,
        code: &str,
        extension_id: Option<&str>,
    ) -> ExtConsoleResultDto {
        let started = Instant::now();
        self.begin_call();

        // The console's own environment needs no extension; one named by the caller must be
        // switched on, approved and written in Luau.
        let requested = extension_id
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != CONSOLE_EXT_ID);
        let resolved = match requested {
            None => Ok(CONSOLE_EXT_ID.to_owned()),
            Some(raw) => self.runnable_id(raw).map_err(|denied| denied.message),
        }
        .and_then(|id| {
            if self.engine.is_loaded(&id) {
                Ok(id)
            } else {
                Err(format!("Extension \"{id}\" is not loaded in the Luau VM."))
            }
        });
        let target = match resolved {
            Ok(id) => id,
            Err(message) => {
                return ExtConsoleResultDto {
                    ok: false,
                    status: Status::NotFound.name().to_owned(),
                    output: String::new(),
                    value: JsonValue::Null,
                    logs: Vec::new(),
                    elapsed_ms: elapsed_ms_since(started),
                    mutated_paths: Vec::new(),
                    error: Some(message),
                    app_actions: Vec::new(),
                };
            }
        };
        let target = target.as_str();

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

        let (logs, mutated_paths, app_actions) = {
            let cap = self.capture.borrow();
            (
                cap.logs.clone(),
                cap.mutated_paths.clone(),
                if result.ok() {
                    cap.app_actions.clone()
                } else {
                    Vec::new()
                },
            )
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
        if let Some(err_msg) = &error {
            let src = if target == CONSOLE_EXT_ID {
                "console"
            } else {
                target
            };
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("error", err_msg, src);
        }

        ExtConsoleResultDto {
            ok,
            status: result.status.name().to_owned(),
            output,
            value,
            logs,
            elapsed_ms: elapsed_ms_since(started),
            mutated_paths,
            error,
            app_actions,
        }
    }

    pub(super) fn sync_live_registry(&self) {
        let mut reg = self.live_registry.lock().unwrap_or_else(|e| e.into_inner());
        reg.extensions.clear();
        for (id, spec) in &self.live_overrides {
            reg.extensions.insert(id.clone(), spec.to_info());
        }
        reg.contributions.clear();
        for c in self.engine.contributions("") {
            if let Some(meta) = self
                .meta
                .iter()
                .find(|m| m.live.is_some() && m.id == c.extension)
            {
                reg.contributions
                    .push(luau_contribution_to_dto(&c.extension, &meta.name, &c));
            }
        }
        for c in self.wasm_engine.contributions("") {
            if let Some(meta) = self
                .meta
                .iter()
                .find(|m| m.live.is_some() && m.id == c.extension)
            {
                reg.contributions
                    .push(luau_contribution_to_dto(&c.extension, &meta.name, &c));
            }
        }
        reg.running_ids = self
            .meta
            .iter()
            .filter(|m| m.live.is_some())
            .map(|m| m.id.clone())
            .collect();
    }

    /// The id code loaded as `live_id` runs under: the one of the page or built-in it shadows
    /// ([`LoadedExtensionMeta::is_named`]), else its own.
    pub(super) fn live_run_id(&self, live_id: &str) -> String {
        self.meta
            .iter()
            .find(|m| m.is_named(live_id))
            .map_or_else(|| live_id.to_owned(), |m| m.id.clone())
    }

    pub(super) fn load_live_extension(
        &mut self,
        spec: LiveExtensionSnapshot,
        dark: bool,
    ) -> LiveLoadOutcome {
        let clean_id = spec.id.trim().to_owned();
        let effective_title = if spec.title.trim().is_empty() {
            clean_id.clone()
        } else {
            spec.title.trim().to_owned()
        };
        let run_id = self.live_run_id(&clean_id);
        let replaced = self.live_overrides.contains_key(&clean_id)
            || self.meta.iter().any(|m| m.is_named(&clean_id));
        let prev_live = self.live_overrides.get(&clean_id).cloned();

        // The calls of the code it takes the place of are over only once validation succeeds.
        if let Some(raw_b64) = spec.wasm_base64.clone() {
            return self.load_live_wasm(
                clean_id,
                effective_title,
                run_id,
                replaced,
                prev_live,
                raw_b64,
                spec.permissions,
                spec.who,
                dark,
            );
        }

        let ext = Extension::new(run_id.clone(), spec.source.clone())
            .permissions(spec.permissions.clone())
            .named(effective_title.clone());
        self.begin_call();
        // The calls of the code it takes the place of are over.
        let waiting: Vec<u64> = self
            .ai_calls
            .iter()
            .filter(|(_, waiting)| waiting.call.extension == run_id)
            .map(|(ticket, _)| *ticket)
            .collect();
        for ticket in waiting {
            self.give_up_model(ticket);
        }
        let res = self.engine.load(&ext);

        if !res.ok() {
            let err_msg = if res.error.is_empty() {
                format!("{effective_title}: load failed ({})", res.status.name())
            } else {
                res.error
            };
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("error", &err_msg, &clean_id);
            // Restore any previous working version so failed code is never kept.
            if let Some(prev) = &prev_live {
                if let Some(bytes) = &prev.wasm_bytes {
                    let prev_plugin = WasmPlugin::new(run_id, bytes.clone())
                        .named(prev.title.clone())
                        .permissions(prev.permissions.clone())
                        .ephemeral(true);
                    let _ = self.wasm_engine.load(&prev_plugin);
                } else {
                    let prev_ext = Extension::new(run_id, prev.source.clone())
                        .permissions(prev.permissions.clone())
                        .named(prev.title.clone());
                    let _ = self.engine.load(&prev_ext);
                }
            } else {
                self.loaded.remove(&run_id);
                self.failed.remove(&run_id);
                self.inputs = None;
                self.refresh_extensions(true);
            }
            let dto = LiveLoadResultDto {
                ok: false,
                id: clean_id,
                title: effective_title,
                replaced: false,
                commands: Vec::new(),
                views: Vec::new(),
                hooks: Vec::new(),
                contributions: 0,
                permissions: spec.permissions,
                theme: None,
                input_rules: None,
                tag_styles: None,
                replaced_views: None,
                line: parse_luau_error_line(&err_msg),
                error: Some(err_msg),
                generation: None,
                abi_version: None,
            };
            return LiveLoadOutcome {
                result: dto,
                previous: None,
                overlay: self.collect_host_overlay(dark),
            };
        }
        // (It has no switch: to load it is to switch it on.)
        self.let_react_again(&run_id);

        // Shadow any built-in WASM plugin of the same id while this live extension is loaded.
        self.wasm_engine.unload(&run_id);
        let key = live_key(&spec.source, &spec.permissions);
        let who = if spec.who.trim().is_empty() {
            "agent".to_owned()
        } else {
            spec.who.trim().to_owned()
        };
        self.live_overrides.insert(
            clean_id.clone(),
            LiveOverride {
                id: clean_id.clone(),
                title: effective_title.clone(),
                source: spec.source,
                permissions: spec.permissions.clone(),
                who,
                wasm_base64: None,
                wasm_bytes: None,
            },
        );
        self.failed.remove(&run_id);
        self.loaded.insert(
            run_id.clone(),
            LoadedRecord {
                key,
                permissions: spec.permissions.clone(),
                error: None,
            },
        );
        self.inputs = None;
        self.refresh_extensions(true);
        self.sync_live_registry();

        let commands: Vec<String> = self
            .engine
            .commands()
            .into_iter()
            .filter(|c| c.extension == run_id)
            .map(|c| c.name)
            .collect();
        let views: Vec<String> = self
            .engine
            .views()
            .into_iter()
            .filter(|v| v.extension == run_id)
            .map(|v| v.name)
            .collect();
        let hooks: Vec<String> = self
            .engine
            .hooks("")
            .into_iter()
            .filter(|h| h.extension == run_id)
            .map(|h| h.event)
            .collect();
        let contributions = self
            .engine
            .contributions("")
            .into_iter()
            .filter(|c| c.extension == run_id)
            .count();
        let has_theme = self.engine.themes().iter().any(|t| t.extension == run_id);
        let input_rules = self
            .engine
            .input_rules()
            .into_iter()
            .filter(|r| r.extension == run_id)
            .count();
        let tag_styles = self
            .engine
            .tag_styles()
            .into_iter()
            .filter(|s| s.extension == run_id)
            .count();
        let replaced_views: Vec<String> = self
            .engine
            .view_replacements()
            .into_iter()
            .filter(|r| r.extension == run_id)
            .map(|r| r.builtin)
            .collect();

        let dto = LiveLoadResultDto {
            ok: true,
            id: clean_id,
            title: effective_title,
            replaced,
            commands,
            views,
            hooks,
            contributions,
            permissions: spec.permissions,
            theme: has_theme.then_some(true),
            input_rules: (input_rules > 0).then_some(input_rules),
            tag_styles: (tag_styles > 0).then_some(tag_styles),
            replaced_views: (!replaced_views.is_empty()).then_some(replaced_views),
            error: None,
            line: None,
            generation: None,
            abi_version: None,
        };
        LiveLoadOutcome {
            result: dto,
            previous: prev_live.map(|p| p.to_snapshot()),
            overlay: self.collect_host_overlay(dark),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn load_live_wasm(
        &mut self,
        clean_id: String,
        effective_title: String,
        run_id: String,
        replaced: bool,
        prev_live: Option<LiveOverride>,
        raw_b64: String,
        permissions: Vec<String>,
        who: String,
        dark: bool,
    ) -> LiveLoadOutcome {
        let fail_dto = |session: &Self, err_msg: String| LiveLoadOutcome {
            result: LiveLoadResultDto {
                ok: false,
                id: clean_id.clone(),
                title: effective_title.clone(),
                replaced: false,
                commands: Vec::new(),
                views: Vec::new(),
                hooks: Vec::new(),
                contributions: 0,
                permissions: permissions.clone(),
                theme: None,
                input_rules: None,
                tag_styles: None,
                replaced_views: None,
                error: Some(err_msg),
                line: None,
                generation: session.wasm_engine.generation_of(&run_id),
                abi_version: session.wasm_engine.abi_version_of(&run_id),
            },
            previous: None,
            overlay: session.collect_host_overlay(dark),
        };

        let cleaned: String = raw_b64.chars().filter(|c| !c.is_whitespace()).collect();
        let Some(bytes) = decode_base64(&cleaned, Base64Mode::Forgiving) else {
            return fail_dto(self, "Invalid base64 in wasmBase64 payload".to_owned());
        };
        if bytes.is_empty() {
            return fail_dto(self, "WASM payload is empty".to_owned());
        }
        if bytes.len() > MAX_WASM_BYTES {
            return fail_dto(
                self,
                format!(
                    "WASM payload exceeds maximum size of {} bytes",
                    MAX_WASM_BYTES
                ),
            );
        }
        if bytes.len() < 8 || &bytes[..4] != WASM_MAGIC {
            return fail_dto(self, "WASM payload missing \\0asm magic header".to_owned());
        }

        let plugin = WasmPlugin::new(run_id.clone(), bytes.clone())
            .named(effective_title.clone())
            .permissions(permissions.clone())
            .ephemeral(true);

        self.begin_call();
        // `WasmEngine::load` stages and swaps atomically: on failure the previous generation stays live.
        let res = self.wasm_engine.load(&plugin);
        if !res.ok() {
            let err_msg = if res.error.is_empty() {
                format!(
                    "{effective_title}: WASM load failed ({})",
                    res.status.name()
                )
            } else {
                res.error
            };
            self.console_log
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push("error", &err_msg, &clean_id);
            return fail_dto(self, err_msg);
        }

        // Now that the new WASM generation committed, end any pending AI calls and shadow Luau.
        let waiting: Vec<u64> = self
            .ai_calls
            .iter()
            .filter(|(_, waiting)| waiting.call.extension == run_id)
            .map(|(ticket, _)| *ticket)
            .collect();
        for ticket in waiting {
            self.give_up_model(ticket);
        }
        self.engine.unload(&run_id);
        self.let_react_again(&run_id);

        let hash = wasm_plugin_hash(&bytes, &permissions);
        let key = format!("live-wasm:{hash}");
        let who = if who.trim().is_empty() {
            "agent".to_owned()
        } else {
            who.trim().to_owned()
        };
        self.live_overrides.insert(
            clean_id.clone(),
            LiveOverride {
                id: clean_id.clone(),
                title: effective_title.clone(),
                source: String::new(),
                permissions: permissions.clone(),
                who,
                wasm_base64: Some(cleaned),
                wasm_bytes: Some(bytes),
            },
        );
        self.failed.remove(&run_id);
        self.loaded.insert(
            run_id.clone(),
            LoadedRecord {
                key,
                permissions: permissions.clone(),
                error: None,
            },
        );
        self.inputs = None;
        self.refresh_extensions(true);
        self.sync_live_registry();

        let commands: Vec<String> = self
            .wasm_engine
            .commands()
            .into_iter()
            .filter(|c| c.extension == run_id)
            .map(|c| c.name)
            .collect();
        let views: Vec<String> = self
            .wasm_engine
            .views()
            .into_iter()
            .filter(|v| v.extension == run_id)
            .map(|v| v.name)
            .collect();
        let hooks: Vec<String> = self
            .wasm_engine
            .hooks("")
            .into_iter()
            .filter(|h| h.extension == run_id)
            .map(|h| h.event)
            .collect();
        let contributions = self
            .wasm_engine
            .contributions("")
            .into_iter()
            .filter(|c| c.extension == run_id)
            .count();
        let has_theme = self
            .wasm_engine
            .themes()
            .iter()
            .any(|t| t.extension == run_id);
        let input_rules = self
            .wasm_engine
            .input_rules()
            .into_iter()
            .filter(|r| r.extension == run_id)
            .count();
        let tag_styles = self
            .wasm_engine
            .tag_styles()
            .into_iter()
            .filter(|s| s.extension == run_id)
            .count();
        let replaced_views: Vec<String> = self
            .wasm_engine
            .view_replacements()
            .into_iter()
            .filter(|r| r.extension == run_id)
            .map(|r| r.builtin)
            .collect();

        let dto = LiveLoadResultDto {
            ok: true,
            id: clean_id,
            title: effective_title,
            replaced,
            commands,
            views,
            hooks,
            contributions,
            permissions,
            theme: has_theme.then_some(true),
            input_rules: (input_rules > 0).then_some(input_rules),
            tag_styles: (tag_styles > 0).then_some(tag_styles),
            replaced_views: (!replaced_views.is_empty()).then_some(replaced_views),
            error: None,
            line: None,
            generation: self.wasm_engine.generation_of(&run_id),
            abi_version: self.wasm_engine.abi_version_of(&run_id),
        };
        LiveLoadOutcome {
            result: dto,
            previous: prev_live.map(|p| p.to_snapshot()),
            overlay: self.collect_host_overlay(dark),
        }
    }

    pub(super) fn inspect_runtime_dto(&self) -> RuntimeInspectResult {
        RuntimeInspectResult {
            runtime: WasmEngine::version(),
            abi_supported: vec![ABI_VERSION_V1, ABI_VERSION_V2],
            plugins: self
                .wasm_engine
                .inspect_runtime()
                .plugins
                .into_iter()
                .map(runtime_plugin_to_dto)
                .collect(),
        }
    }

    pub(super) fn list_plugin_docs_dto(&self) -> PluginDocsListResult {
        PluginDocsListResult {
            plugins: self
                .wasm_engine
                .list_docs()
                .into_iter()
                .map(|d| PluginDocSummaryDto {
                    id: d.id,
                    name: d.name,
                    description: d.description,
                    has_readme: d.has_readme,
                    topics: d.topics,
                })
                .collect(),
        }
    }

    pub(super) fn read_plugin_doc_dto(
        &self,
        plugin_id: &str,
        topic: Option<&str>,
        outline: bool,
        section: Option<&str>,
    ) -> Result<PluginDocsReadResult, String> {
        let doc = self
            .wasm_engine
            .read_doc(plugin_id, topic, outline, section)?;
        Ok(PluginDocsReadResult {
            id: doc.id,
            topic: doc.topic,
            title: doc.title,
            content: doc.content,
            outline: doc
                .outline
                .into_iter()
                .map(|h| PluginDocHeadingDto {
                    level: h.level,
                    title: h.title,
                    line: h.line,
                })
                .collect(),
        })
    }

    pub(super) fn unload_live_extension(
        &mut self,
        id: &str,
        dark: bool,
    ) -> (LiveUnloadResultDto, ExtensionAppOverlayDto) {
        // By the id it was loaded with, or by the one it runs under in the lists.
        let named = id.trim();
        let clean_id = self
            .meta
            .iter()
            .filter(|m| m.id == named)
            .find_map(|m| m.live.as_ref())
            .filter(|_| !self.live_overrides.contains_key(named))
            .map_or_else(|| named.to_owned(), |(live_id, _)| live_id.clone());
        let clean_id = clean_id.as_str();
        let unloaded = self.live_overrides.remove(clean_id).is_some();
        if unloaded {
            self.unload_extension(clean_id);
            self.inputs = None;
            self.refresh_extensions(true);
            self.sync_live_registry();
        }
        let live: Vec<String> = self.live_overrides.keys().cloned().collect();
        (
            LiveUnloadResultDto {
                id: clean_id.to_owned(),
                unloaded,
                live,
            },
            self.collect_host_overlay(dark),
        )
    }

    pub(super) fn reload_all(
        &mut self,
        enabled_map: Option<&EnabledMap>,
        dark: bool,
    ) -> (LiveReloadResultDto, ExtensionAppOverlayDto) {
        let non_live: Vec<String> = self
            .loaded
            .keys()
            .filter(|id| !self.live_overrides.contains_key(*id))
            .cloned()
            .collect();
        for id in non_live {
            self.unload_extension(&id);
        }
        self.failed
            .retain(|id, _| self.live_overrides.contains_key(id));
        self.inputs = None;
        self.follow(enabled_map);
        self.sync_live_registry();
        let reloaded = self.loaded.len();
        let live: Vec<String> = self.live_overrides.keys().cloned().collect();
        (
            LiveReloadResultDto { reloaded, live },
            self.collect_host_overlay(dark),
        )
    }

    pub(super) fn extension_display_title(&self, ext_id: &str) -> String {
        if let Some(meta) = self
            .meta
            .iter()
            .find(|m| m.id == ext_id || m.runs_as.as_deref() == Some(ext_id))
            && !meta.name.trim().is_empty()
        {
            return meta.name.clone();
        }
        let builtin = builtin_name(ext_id, &self.locale);
        if !builtin.trim().is_empty() {
            builtin
        } else {
            ext_id.to_owned()
        }
    }

    /// The question a suspended call asks the user; `None` for a call that asks none.
    pub(super) fn build_suspended_question(
        &mut self,
        result: &CallResult,
        call: &OpenCall,
    ) -> Option<ExtSuspendedQuestionDto> {
        let (ext_id, is_wasm) = (call.extension.as_str(), call.is_wasm);
        if result.status != Status::Suspended {
            return None;
        }
        let kind = result.value.get("kind").to_qstring();
        if !matches!(kind.as_str(), "ask" | "choose" | "form") {
            return None;
        }

        let raw_heading = if kind == "form" {
            let t = result.value.get("title").to_qstring();
            if !t.is_empty() {
                t
            } else {
                result.value.get("prompt").to_qstring()
            }
        } else {
            let p = result.value.get("prompt").to_qstring();
            if !p.is_empty() {
                p
            } else {
                result.value.get("title").to_qstring()
            }
        };
        let (title, details) = match raw_heading.split_once('\n') {
            Some((first, rest)) => (first.trim().to_owned(), rest.trim().to_owned()),
            None => (
                raw_heading.trim().to_owned(),
                result.value.get("details").to_qstring(),
            ),
        };
        let placeholder = result.value.get("placeholder").to_qstring();
        let default_value = ["defaultValue", "default", "value"]
            .into_iter()
            .find_map(|key| {
                let v = result.value.get(key);
                (!v.is_null()).then(|| v.to_qstring())
            })
            .unwrap_or_default();

        let options = if kind == "choose" {
            result
                .value
                .get("options")
                .to_list()
                .iter()
                .map(Variant::to_qstring)
                .collect()
        } else {
            Vec::new()
        };

        let fields = if kind == "form" {
            result
                .value
                .get("fields")
                .to_list()
                .iter()
                .enumerate()
                .map(|(idx, item)| parse_question_field(item, idx))
                .collect()
        } else {
            Vec::new()
        };

        // (The window shows one question at a time: this one takes an older one's place.)
        self.cancel_questions(|_| true);
        self.suspended_meta
            .insert((result.call, is_wasm), (ext_id.to_owned(), call.ai_rounds));

        Some(ExtSuspendedQuestionDto {
            serial: result.call,
            kind,
            extension_id: ext_id.to_owned(),
            extension_title: self.extension_display_title(ext_id),
            title,
            details,
            placeholder,
            default_value,
            options,
            fields,
            is_wasm,
        })
    }

    /// Answers what the caller answered beforehand (`given`); comes back with the call ended, or
    /// suspended on a question for the user or on `brulion.ai`.
    pub(super) fn resolve_or_suspend(
        &self,
        mut result: CallResult,
        given: &mut GivenAnswers,
        is_wasm: bool,
    ) -> CallResult {
        let resume = |call: i64, ans: &Variant| self.resume_engine_call(is_wasm, call, ans);
        let args = &given.args;
        let mut steps = 0;
        while result.status == Status::Suspended && steps < 4 {
            steps += 1;
            let kind = result.value.get("kind").to_qstring();
            if kind == "choose" {
                let options = result.value.get("options").to_list();
                let explicit = (!given.choice_used)
                    .then(|| {
                        args.get("choice")
                            .or_else(|| args.get("plan"))
                            .or_else(|| args.get("answer"))
                            .map(Variant::to_qstring)
                            .filter(|s| !s.is_empty())
                    })
                    .flatten();
                if let Some(choice) = explicit {
                    given.choice_used = true;
                    result = resume(result.call, &vtext(choice));
                    continue;
                }
                if options.len() == 1 {
                    result = resume(result.call, &options[0]);
                    continue;
                }
                // Keep the suspended call alive so the UI can present the choice modal.
                return result;
            }
            if kind == "ask" {
                if !given.ask_used
                    && let Some(answer) = args.get("answer").or_else(|| args.get("value"))
                    && !answer.is_null()
                {
                    given.ask_used = true;
                    result = resume(result.call, answer);
                    continue;
                }
                // Keep the suspended call alive so the UI can present the text prompt modal.
                return result;
            }
            if kind == "form" {
                if !given.form_used
                    && let Some(answer @ Variant::Map(_)) = args.get("form")
                {
                    given.form_used = true;
                    result = resume(result.call, answer);
                    continue;
                }
                // Keep the suspended call alive so the UI can present the form modal.
                return result;
            }
            if kind == "ai" {
                return result;
            }
            self.cancel_engine_call(is_wasm, result.call);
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
        result
    }

    pub(super) fn eval_macro(
        &mut self,
        extension_id: &str,
        macro_name: &str,
        arguments: &str,
        page_path: Option<&str>,
    ) -> ExtMacroEvalResultDto {
        let run_id = match self.callable_id(extension_id) {
            Ok(id) => id,
            Err(denied) => {
                return ExtMacroEvalResultDto {
                    ok: false,
                    text: String::new(),
                    state: denied.state.to_owned(),
                    error: Some(denied.message),
                };
            }
        };
        let ext_id = run_id.as_str();
        let name = macro_name.trim();
        let is_wasm = self.wasm_engine.is_loaded(ext_id);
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
        // Luau's budget is in milliseconds (`MACRO_TIMEOUT_MS`), a plugin's in instructions.
        let result = if is_wasm {
            self.wasm_engine.run_macro(ext_id, name, &ctx, None)
        } else {
            self.engine.run_macro(
                ext_id,
                name,
                &ctx,
                brulion_extensions::macros::MACRO_TIMEOUT_MS,
            )
        };
        if result.status == Status::NotFound {
            return ExtMacroEvalResultDto {
                ok: false,
                text: String::new(),
                state: "unknown".to_owned(),
                error: Some(if result.error.is_empty() {
                    format!("Macro '{ext_id}/{name}' not found.")
                } else {
                    result.error
                }),
            };
        }
        if result.status == Status::Ok {
            let comma = brulion_dates::decimal_comma(brulion_dates::ui_locale_or(&self.locale));
            let view = brulion_extensions::macros::macro_view_from(&result.value, comma);
            if view.state != brulion_markdown::MacroViewState::Ok {
                return ExtMacroEvalResultDto {
                    ok: false,
                    text: String::new(),
                    state: "error".to_owned(),
                    error: Some(view.message),
                };
            }
            let text = if view.pieces.is_empty() {
                "—".to_owned()
            } else {
                view.pieces
                    .iter()
                    .map(|p| {
                        if p.text.is_empty() {
                            p.page.as_str()
                        } else {
                            p.text.as_str()
                        }
                    })
                    .collect::<String>()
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

    /// Goes on with the call that asked question `call_id`; how far it came.
    pub(super) fn answer_question(
        &mut self,
        call_id: i64,
        is_wasm: bool,
        cancelled: bool,
        answer_json: Option<&JsonValue>,
    ) -> CallStep {
        let started = Instant::now();
        self.begin_call();
        let owner = self.suspended_meta.remove(&(call_id, is_wasm));
        if cancelled {
            self.cancel_engine_call(is_wasm, call_id);
            return CallStep::Done(CallDone::Command(Box::new(ExtCommandResultDto {
                ok: true,
                output: "Cancelled".to_owned(),
                error: None,
                ..ExtCommandResultDto::failed(started, String::new())
            })));
        }
        let Some((extension, ai_rounds)) = owner else {
            return CallStep::Done(CallDone::Command(Box::new(ExtCommandResultDto::failed(
                started,
                "Suspended call could not be resumed.".to_owned(),
            ))));
        };
        let answer = answer_json
            .map(serde_json_to_variant)
            .unwrap_or(Variant::Null);
        let result = self.resume_engine_call(is_wasm, call_id, &answer);
        self.go_on(
            result,
            OpenCall {
                extension,
                origin: CallOrigin::Command,
                is_wasm,
                started,
                answers: GivenAnswers::default(),
                done: CallCapture::default(),
                ai_rounds,
            },
        )
    }
}
