//! View rendering, action dispatch, command invocation, and suspended `brulion.ai` call steps.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::time::Instant;

use brulion_app_shell::{MAX_PALETTE_COMMANDS, one_line_label};
use brulion_extensions::viewtree::parse_view;
use brulion_extensions::{CallResult, Status, Variant, VariantExt, VariantMap, ViewInfo, vtext};
use brulion_wasm_plugins::WasmEngine;
use serde_json::Value as JsonValue;
use tokio::sync::oneshot;

use crate::extensions_ai::{AiTicket, refusal};

use super::calls::{
    AI_REACTION_ENDED, AiCall, CallCapture, CallDone, CallOrigin, CallStep, GivenAnswers, OpenCall,
    ReactionDone,
};
use super::convert::{
    elapsed_ms_since, extract_action_feedback, extract_view_title, format_variant_output,
    json_object_into_variant_map, localized_view_title, resolve_view_id, variant_map_to_serde_json,
    variant_to_serde_json, view_lines_to_ast, view_sort_priority,
};
use super::dto::{
    ExtActionResultDto, ExtCommandResultDto, ExtNodeDto, ExtTimerDto, ExtViewResultDto,
    ExtVmListDto, ExtensionCommandRefDto, ExtensionRuntimeDto, ExtensionViewRefDto,
};
use super::policy::{Denied, canonical_ext_id};
use super::session::{Parked, RunState, SharedVmState, VmSession};
use super::{AI_CALL_SEQ, MAX_AI_ROUNDS, MAX_AI_WAITING};

impl VmSession {
    /// The id to call `raw_id` by in the engines — or why it may not be called: it is switched
    /// off, waits for approval, or is not there. Takes an id of the list, a macro's short id
    /// and the built-ins' other names.
    pub(super) fn runnable_id(&self, raw_id: &str) -> Result<String, Denied> {
        let wanted = canonical_ext_id(raw_id.trim());
        let found = self.meta.iter().find(|m| m.id == wanted).or_else(|| {
            self.meta
                .iter()
                .filter(|m| !m.alias.is_empty() && m.alias == wanted)
                .min_by_key(|m| m.state != RunState::Running)
        });
        let Some(meta) = found else {
            return Err(Denied {
                state: "unknown",
                message: format!("Extension \"{wanted}\" is not installed in this notebook."),
            });
        };
        match meta.state {
            RunState::Running => {
                let run_id = meta.runs_as.clone().unwrap_or_else(|| meta.id.clone());
                if self.loaded.contains_key(&run_id) {
                    Ok(run_id)
                } else {
                    Err(Denied {
                        state: "error",
                        message: format!("Extension \"{}\" has no code to run.", meta.name),
                    })
                }
            }
            RunState::Off => Err(Denied {
                state: "off",
                message: format!(
                    "Extension \"{}\" is switched off on this device.",
                    meta.name
                ),
            }),
            RunState::Approval => Err(Denied {
                state: "approval",
                message: format!(
                    "Extension \"{}\" requires approval on this device before it can run.",
                    meta.name
                ),
            }),
            RunState::Blocked => Err(Denied {
                state: "blocked",
                message: meta.errors.last().cloned().unwrap_or_else(|| {
                    format!("Extension \"{}\" cannot run on this device.", meta.name)
                }),
            }),
            RunState::Error => Err(Denied {
                state: "error",
                message: meta
                    .errors
                    .last()
                    .cloned()
                    .unwrap_or_else(|| format!("Extension \"{}\" failed to load.", meta.name)),
            }),
        }
    }

    pub(super) fn all_commands(&self) -> Vec<brulion_extensions::CommandInfo> {
        let mut out = self.wasm_engine.commands();
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    pub(super) fn all_views(&self) -> Vec<ViewInfo> {
        let mut out = self.wasm_engine.views();
        out.sort_by(|a, b| (&a.extension, &a.name).cmp(&(&b.extension, &b.name)));
        out
    }

    pub(super) fn list_dto(&self) -> ExtVmListDto {
        let all_commands = self.all_commands();
        let all_views = self.all_views();

        let extensions = self
            .meta
            .iter()
            .map(|m| {
                let commands: Vec<ExtensionCommandRefDto> = all_commands
                    .iter()
                    .filter(|c| c.extension == m.id && c.is_offered())
                    .take(MAX_PALETTE_COMMANDS)
                    .map(|c| ExtensionCommandRefDto {
                        id: c.name.clone(),
                        label: one_line_label(&c.label, &c.name),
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
                        panel: (!v.panel.is_empty()).then(|| v.panel.clone()),
                    })
                    .collect();

                let mut errors = m.errors.clone();
                if m.state == RunState::Approval {
                    errors.push(format!(
                        "Extension \"{}\" requires approval on this device before it can run.",
                        m.name
                    ));
                }

                let runs_as = m.runs_as.as_ref().unwrap_or(&m.id);
                let generation = self.wasm_engine.generation_of(runs_as);
                let abi_version = self.wasm_engine.abi_version_of(runs_as);
                let source_lang = self
                    .wasm_engine
                    .manifest_of(runs_as)
                    .map(|mf| mf.source_lang)
                    .filter(|s| !s.trim().is_empty());
                ExtensionRuntimeDto {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    description: m.description.clone(),
                    builtin: m.builtin,
                    enabled: m.state == RunState::Running,
                    state: m.state.name().to_owned(),
                    permissions: m.permissions.clone(),
                    path: m.path.clone(),
                    commands,
                    views,
                    errors,
                    hooks: self
                        .reactions
                        .hooks()
                        .iter()
                        .filter(|h| h.extension == *runs_as)
                        .map(|h| h.event.clone())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                    reactions_stopped: self.stopped.get(runs_as).cloned(),
                    live: m.live.as_ref().map(|(_, who)| one_line_label(who, "agent")),
                    ephemeral: m.live.is_some(),
                    generation,
                    abi_version,
                    source_lang,
                }
            })
            .collect();

        ExtVmListDto {
            available: true,
            vm_version: WasmEngine::version(),
            extensions,
            active_vault_path: Some(self.vault_root.clone()),
            pending_ephemeral: self.pending_ephemeral_dtos(),
        }
    }

    pub(super) fn render_view(
        &mut self,
        extension_id: &str,
        requested_view: Option<&str>,
        params_json: Option<&JsonValue>,
    ) -> ExtViewResultDto {
        let started = Instant::now();
        self.begin_call();

        let run_id = match self.runnable_id(extension_id) {
            Ok(id) => id,
            Err(denied) => {
                let shown = extension_id.trim();
                return ExtViewResultDto {
                    extension_id: shown.to_owned(),
                    view_id: requested_view.unwrap_or_default().to_owned(),
                    title: shown.to_owned(),
                    generation: 0,
                    root: ExtNodeDto::Alert {
                        title: shown.to_owned(),
                        text: denied.message.clone(),
                        tone: "warning".to_owned(),
                    },
                    logs: Vec::new(),
                    elapsed_ms: elapsed_ms_since(started),
                    timer: None,
                    error: Some(denied.message),
                };
            }
        };
        let ext_id = run_id.as_str();
        let generation = self.wasm_engine.generation_of(ext_id).unwrap_or(0);
        let all_views = self.all_views();
        let Some(view_id) = resolve_view_id(ext_id, requested_view, &all_views) else {
            return ExtViewResultDto {
                extension_id: ext_id.to_owned(),
                view_id: requested_view.unwrap_or_default().to_owned(),
                title: ext_id.to_owned(),
                generation,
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

        if self.is_parked_for_model(ext_id) {
            return self.last_rendered_view(ext_id, &view_id);
        }

        let mut params = VariantMap::new();
        params.insert("shown".into(), vtext("page"));
        json_object_into_variant_map(params_json, &mut params);
        self.last_view_params
            .insert((ext_id.to_owned(), view_id.clone()), params.clone());

        let result = self.wasm_engine.render(ext_id, &view_id, &params);
        self.apply_timer_calls();
        let (logs, mut timer) = {
            let cap = self.capture.borrow();
            (cap.logs.clone(), cap.last_timer.clone())
        };
        if timer.is_none() {
            timer = self
                .timers
                .active_for(ext_id, (self.wall_now_ms.borrow())())
                .map(|(remaining, spec)| ExtTimerDto {
                    extension_id: ext_id.to_owned(),
                    seconds: remaining,
                    label: spec.label.clone(),
                    message: spec.message.clone(),
                });
        }

        if !result.ok() {
            if result.status == Status::Suspended {
                self.wasm_engine.cancel_call(result.call);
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
                generation,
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

        let dto = ExtViewResultDto {
            extension_id: ext_id.to_owned(),
            view_id: view_id.clone(),
            title,
            generation,
            root,
            logs,
            elapsed_ms: elapsed_ms_since(started),
            timer,
            error: None,
        };
        self.last_rendered_views
            .insert((ext_id.to_owned(), view_id), dto.clone());
        dto
    }

    /// Starts an action of a view; how far it came.
    pub(super) fn start_action(
        &mut self,
        extension_id: &str,
        requested_view: Option<&str>,
        action_id: &str,
        payload: Option<&JsonValue>,
        form_state: Option<&JsonValue>,
    ) -> CallStep {
        let started = Instant::now();
        self.begin_call();
        let refused = |view: ExtViewResultDto, error: String| {
            CallStep::Done(CallDone::Action(Box::new(ExtActionResultDto {
                ok: false,
                view,
                toast: None,
                toast_tone: None,
                mutated_paths: Vec::new(),
                open_page: None,
                question: None,
                error: Some(error),
                app_actions: Vec::new(),
            })))
        };

        let ext_id = match self.callable_id(extension_id) {
            Ok(id) => id,
            Err(denied) => {
                let view = self.render_view(extension_id, requested_view, None);
                return refused(view, denied.message);
            }
        };
        let all_views = self.all_views();
        let Some(view_id) = resolve_view_id(&ext_id, requested_view, &all_views) else {
            let view = self.render_view(&ext_id, requested_view, None);
            let err = format!("No view registered for extension \"{ext_id}\"");
            return refused(view, err);
        };

        // Merge static default payload first, then user-entered form_state so live form inputs win.
        let mut args = VariantMap::new();
        json_object_into_variant_map(payload, &mut args);
        json_object_into_variant_map(form_state, &mut args);

        let is_wasm = true;
        let result = self
            .wasm_engine
            .act(&ext_id, &view_id, action_id.trim(), &args);
        self.go_on(
            result,
            OpenCall {
                extension: ext_id,
                origin: CallOrigin::Action { view_id },
                is_wasm,
                started,
                answers: GivenAnswers {
                    args,
                    ..GivenAnswers::default()
                },
                done: CallCapture::default(),
                ai_rounds: 0,
            },
        )
    }

    /// Starts a command; how far it came. `page`: the name of the page on screen (`ctx.page`).
    pub(super) fn start_command(
        &mut self,
        extension_id: &str,
        command_id: &str,
        args_json: Option<&JsonValue>,
        page: Option<&str>,
    ) -> CallStep {
        let started = Instant::now();
        self.begin_call();

        let ext_id = match self.callable_id(extension_id) {
            Ok(id) => id,
            Err(denied) => {
                return CallStep::Done(CallDone::Command(Box::new(ExtCommandResultDto::failed(
                    started,
                    denied.message,
                ))));
            }
        };
        let cmd_id = command_id.trim();

        let mut arg_map = VariantMap::new();
        json_object_into_variant_map(args_json, &mut arg_map);

        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(page.unwrap_or_default()));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert("args".into(), Variant::Map(arg_map.clone()));

        let is_wasm = true;
        // (A plugin is in one call at a time, and the user went on without answering it.)
        self.cancel_questions(|asking| asking == ext_id);
        let result = self.wasm_engine.run_command(&ext_id, cmd_id, &ctx);
        self.go_on(
            result,
            OpenCall {
                extension: ext_id,
                origin: CallOrigin::Command,
                is_wasm,
                started,
                answers: GivenAnswers {
                    args: arg_map,
                    ..GivenAnswers::default()
                },
                done: CallCapture::default(),
                ai_rounds: 0,
            },
        )
    }

    /// The answer `answer` of the model to the call `ticket` waits with; `None` when that call is
    /// gone, or a reaction's that may not run any more.
    /// `switches`: [`ReactionFeed::switches`] when the app was asked whether it may be used.
    pub(super) fn answer_model(
        &mut self,
        ticket: u64,
        answer: VariantMap,
        switches: u64,
    ) -> Option<CallStep> {
        let asked = &self.ai_calls.get(&ticket)?.call.origin;
        if matches!(asked, CallOrigin::Reaction { .. })
            && !self.feed.may_use_answer(&self.notebook(), switches)
        {
            self.give_up_model(ticket);
            return None;
        }
        let waiting = self.ai_calls.remove(&ticket)?;
        self.begin_call();
        let is_reaction = matches!(waiting.call.origin, CallOrigin::Reaction { .. });
        {
            let mut writes = self.reaction_writes.borrow_mut();
            (writes.counting, writes.made) = (is_reaction, false);
        }
        let result = self.resume_engine_call(
            waiting.call.is_wasm,
            waiting.engine_call,
            &Variant::Map(answer),
        );
        let depth = waiting.call.depth_of_writes();
        let mut step = self.go_on(result, waiting.call);
        self.reaction_writes.borrow_mut().counting = false;
        self.stop_reactions();
        self.settle(depth);
        if let CallStep::Done(CallDone::Reaction(done)) = &mut step {
            done.notices.append(&mut self.untold);
        }
        Some(step)
    }

    /// Drops a call nobody will answer any more.
    pub(super) fn give_up_model(&mut self, ticket: u64) {
        if let Some(waiting) = self.ai_calls.remove(&ticket) {
            self.cancel_engine_call(waiting.call.is_wasm, waiting.engine_call);
            if matches!(waiting.call.origin, CallOrigin::Reaction { .. }) {
                self.console_line("error", AI_REACTION_ENDED, &waiting.call.extension);
            }
        }
    }

    /// Cancels the questions for the user that the extensions `of` ask: nobody can answer them
    /// any more.
    pub(super) fn cancel_questions(&mut self, of: impl Fn(&str) -> bool) {
        let mut cancelled = Vec::new();
        self.suspended_meta.retain(|&question, (extension, _)| {
            let kept = !of(extension);
            if !kept {
                cancelled.push(question);
            }
            kept
        });
        for (call, is_wasm) in cancelled {
            self.cancel_engine_call(is_wasm, call);
        }
    }

    /// The session closes: what its reactions wrote and showed counts on when the notebook is
    /// opened again within the hour.
    pub(super) fn keep_spent(&self, shared: &SharedVmState) {
        let spent = (self.reaction_writes.take(), self.shown.take());
        let mut all = shared.spent.lock().unwrap_or_else(|e| e.into_inner());
        all.insert(self.vault_root.clone(), spent);
    }

    /// A call begins, or goes on ([`Self::unpark`] brings back what it knew).
    pub(super) fn begin_call(&self) {
        self.capture.borrow_mut().reset_call();
        self.seen.take();
    }

    /// The call `call` waits for an answer from here on, maybe for minutes.
    pub(super) fn park(&self, extension: &str, is_wasm: bool, call: i64) {
        let index = self.index.borrow();
        let paths = index.paths();
        let texts = paths.iter();
        let texts = texts.filter_map(|path| Some((path.clone(), index.content(path)?)));
        let parked = Parked {
            extension: extension.to_owned(),
            texts: texts.collect(),
            names: index.names_now(),
            seen: self.seen.take(),
        };
        self.parked.borrow_mut().insert((call, is_wasm), parked);
    }

    /// … and goes on: what others changed meanwhile it has to read again before it writes over it.
    pub(super) fn unpark(&self, is_wasm: bool, call: i64) {
        let Some(parked) = self.parked.borrow_mut().remove(&(call, is_wasm)) else {
            return;
        };
        let index = self.index.borrow();
        let mut seen = parked.seen;
        seen.others_changed_names(parked.names, &index.names_now());
        for path in index.paths().iter() {
            let now = index.content(path);
            if now.as_deref() != parked.texts.get(path).map(|text| &**text) {
                seen.read_again.insert(path.to_string());
            }
        }
        self.seen.replace(seen);
    }

    pub(super) fn cancel_engine_call(&self, is_wasm: bool, call: i64) {
        self.parked.borrow_mut().remove(&(call, is_wasm));
        self.wasm_engine.cancel_call(call);
    }

    pub(super) fn resume_engine_call(
        &self,
        is_wasm: bool,
        call: i64,
        answer: &Variant,
    ) -> CallResult {
        self.unpark(is_wasm, call);
        self.wasm_engine.resume_call(call, answer)
    }

    /// The id to call `raw_id` by ([`Self::runnable_id`]), unless it is a WASM plugin whose
    /// instance is parked in a call that waits for the model: it cannot be entered again before.
    pub(super) fn callable_id(&self, raw_id: &str) -> Result<String, Denied> {
        let id = self.runnable_id(raw_id)?;
        if self.is_parked_for_model(&id) {
            return Err(Denied {
                state: "error",
                message: format!(
                    "Extension \"{}\" is waiting for the AI model's answer. Try again when it has come.",
                    self.extension_display_title(&id)
                ),
            });
        }
        Ok(id)
    }

    pub(super) fn is_parked_for_model(&self, ext_id: &str) -> bool {
        self.ai_calls
            .values()
            .any(|w| w.call.is_wasm && w.call.extension == ext_id)
    }

    /// Takes a call from `result` — what the engine came back with — to its end, to a question
    /// for the user, or to a `brulion.ai` that somebody has to answer ([`Self::answer_model`]).
    pub(super) fn go_on(&mut self, mut result: CallResult, mut call: OpenCall) -> CallStep {
        loop {
            self.count_answer(&mut call);
            if let CallOrigin::Reaction { hook, .. } = &call.origin
                && result.status == Status::Suspended
                && result.value.get("kind").to_qstring() != "ai"
            {
                self.cancel_engine_call(call.is_wasm, result.call);
                result = CallResult {
                    status: Status::Error,
                    value: Variant::Null,
                    error: format!(
                        "brulion.on(\"{}\"): a hook cannot ask a question",
                        hook.event
                    ),
                    call: 0,
                };
                break;
            }
            result = self.resolve_or_suspend(result, &mut call.answers, call.is_wasm);
            if result.status != Status::Suspended || result.value.get("kind").to_qstring() != "ai" {
                break;
            }
            call.ai_rounds = call.ai_rounds.saturating_add(1);
            if call.ai_rounds > MAX_AI_ROUNDS {
                // (Not an error the script could catch and go on asking after.)
                self.cancel_engine_call(call.is_wasm, result.call);
                result = CallResult {
                    status: Status::Error,
                    value: Variant::Null,
                    error: format!("brulion.ai: asked more than {MAX_AI_ROUNDS} times in one call"),
                    call: 0,
                };
                break;
            }
            match self.model_request(&result, &call) {
                Ok(request) => {
                    call.done.absorb(&self.capture.borrow());
                    self.park(&call.extension, call.is_wasm, result.call);
                    let id = AI_CALL_SEQ.fetch_add(1, Ordering::Relaxed);
                    let (alive, call_gone) = oneshot::channel();
                    let ticket = Box::new(AiTicket {
                        id,
                        extension: call.extension.clone(),
                        is_reaction: matches!(call.origin, CallOrigin::Reaction { .. }),
                        request,
                        mutated_paths: call.done.mutated_paths.clone(),
                        call_gone,
                    });
                    let origin = call.origin.clone();
                    self.ai_calls.insert(
                        id,
                        AiCall {
                            engine_call: result.call,
                            call,
                            _alive: alive,
                        },
                    );
                    return CallStep::Model { ticket, origin };
                }
                // Refused before anything is sent: the script gets the error at its line.
                Err(why) => {
                    result = self.resume_engine_call(
                        call.is_wasm,
                        result.call,
                        &Variant::Map(refusal(&why)),
                    );
                }
            }
        }
        call.done.absorb(&self.capture.borrow());
        if result.status == Status::Suspended {
            self.park(&call.extension, call.is_wasm, result.call);
        }
        let seen = self.seen.take();
        CallStep::Done(match call.origin.clone() {
            CallOrigin::Action { view_id } => {
                CallDone::Action(Box::new(self.finish_action(&result, call, view_id)))
            }
            CallOrigin::Command => CallDone::Command(Box::new(self.finish_command(result, call))),
            CallOrigin::Reaction { hook, .. } => {
                self.finish_reaction(&result, &hook, seen.encrypted_day);
                if result.ok()
                    && !call.done.app_actions.is_empty()
                    && let Some(host) = self
                        .host_bridge
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone()
                {
                    let actions = std::mem::take(&mut call.done.app_actions);
                    if let Err(err) = host.apply_app_actions(actions) {
                        log::warn!(
                            "extension {}: brulion.app action failed: {err}",
                            hook.extension
                        );
                    }
                }
                // (A message nobody asked for says whose it is.)
                let title = one_line_label(
                    &self.extension_display_title(&hook.extension),
                    &hook.extension,
                );
                let notices = call.done.notices.iter();
                CallDone::Reaction(ReactionDone {
                    mutated_paths: call.done.mutated_paths,
                    notices: notices.map(|n| format!("{title}: {n}")).collect(),
                    #[cfg(test)]
                    notifications: call.done.notifications,
                })
            }
        })
    }

    /// The request of a call that stopped at `brulion.ai` — checked, limited, and only from an
    /// extension that may ask a model.
    pub(super) fn model_request(
        &self,
        result: &CallResult,
        call: &OpenCall,
    ) -> Result<brulion_ai::Request, String> {
        // (The engines refuse the call without the permission; this is the second lock.)
        let permitted = self
            .loaded
            .get(&call.extension)
            .is_some_and(|record| record.permissions.iter().any(|p| p == "ai"));
        if !permitted {
            return Err("permission denied: ai".to_owned());
        }
        let waiting = self
            .ai_calls
            .values()
            .filter(|w| w.call.extension == call.extension)
            .count();
        if waiting >= MAX_AI_WAITING {
            return Err(format!(
                "{MAX_AI_WAITING} requests are already waiting for an answer"
            ));
        }
        let request = brulion_ai::request_from(&result.value.get("request").to_map(), None)?;
        if matches!(call.origin, CallOrigin::Reaction { .. }) {
            let mut so_far = self.reaction_writes.borrow_mut();
            so_far.ask(&call.extension, Instant::now())?;
        }
        Ok(request)
    }

    pub(super) fn finish_action(
        &mut self,
        result: &CallResult,
        call: OpenCall,
        view_id: String,
    ) -> ExtActionResultDto {
        let ext_id = call.extension.as_str();
        let feedback = extract_action_feedback(result);
        let question = self.build_suspended_question(result, &call);
        let open_page = feedback.open_page.or(call.done.open_page);
        let action_error = if result.ok() || question.is_some() {
            None
        } else if result.error.is_empty() {
            Some(format!("Action failed: {}", result.status.name()))
        } else {
            Some(result.error.clone())
        };

        // Re-render freshly using cached params for this view so UI reflects new vault & VM state.
        // For a suspended WASM call, reuse the last rendered view rather than re-entering a
        // parked `wasmi` store while its `TypedResumableCall` is alive.
        let mut rendered = if question.is_some() && call.is_wasm {
            self.last_rendered_view(ext_id, &view_id)
        } else {
            let cached_params = self
                .last_view_params
                .get(&(ext_id.to_owned(), view_id.clone()))
                .map(variant_map_to_serde_json);
            self.render_view(ext_id, Some(&view_id), cached_params.as_ref())
        };
        let mut logs = call.done.logs;
        logs.append(&mut rendered.logs);
        rendered.logs = logs;

        let app_actions = if action_error.is_none() && question.is_none() {
            call.done.app_actions
        } else {
            Vec::new()
        };
        ExtActionResultDto {
            ok: action_error.is_none(),
            view: rendered,
            toast: feedback.toast,
            toast_tone: feedback.toast_tone,
            mutated_paths: call.done.mutated_paths,
            open_page,
            question,
            error: action_error,
            app_actions,
        }
    }

    /// The view as it was drawn last, or an empty one.
    pub(super) fn last_rendered_view(&self, ext_id: &str, view_id: &str) -> ExtViewResultDto {
        self.last_rendered_views
            .get(&(ext_id.to_owned(), view_id.to_owned()))
            .cloned()
            .unwrap_or_else(|| ExtViewResultDto {
                extension_id: ext_id.to_owned(),
                view_id: view_id.to_owned(),
                title: self.extension_display_title(ext_id),
                generation: self.wasm_engine.generation_of(ext_id).unwrap_or(0),
                root: ExtNodeDto::Stack {
                    children: Vec::new(),
                },
                logs: Vec::new(),
                elapsed_ms: 0,
                timer: None,
                error: None,
            })
    }

    pub(super) fn finish_command(
        &mut self,
        result: CallResult,
        call: OpenCall,
    ) -> ExtCommandResultDto {
        let feedback = extract_action_feedback(&result);
        let question = self.build_suspended_question(&result, &call);
        let result_ok = result.ok();
        let ok = result_ok || question.is_some();
        let (output, value) = if result_ok {
            (
                format_variant_output(&result.value),
                variant_to_serde_json(&result.value),
            )
        } else {
            (String::new(), JsonValue::Null)
        };
        let error = if ok {
            None
        } else if result.error.is_empty() {
            Some(format!("Command failed: {}", result.status.name()))
        } else {
            Some(result.error)
        };
        let app_actions = if result_ok && question.is_none() {
            call.done.app_actions
        } else {
            Vec::new()
        };
        ExtCommandResultDto {
            ok,
            output,
            value,
            logs: call.done.logs,
            toast: feedback.toast,
            toast_tone: feedback.toast_tone,
            open_page: feedback.open_page.or(call.done.open_page),
            mutated_paths: call.done.mutated_paths,
            elapsed_ms: elapsed_ms_since(call.started),
            question,
            error,
            app_actions,
        }
    }

    /// Returns whether `ext_id` is permitted to run under the given `restricted_mode` flag.
    fn allowed_under_restricted_mode(&self, run_id: &str, restricted_mode: bool) -> bool {
        if !restricted_mode {
            return true;
        }
        self.meta
            .iter()
            .find(|m| m.id == run_id || m.runs_as.as_deref() == Some(run_id))
            .is_some_and(|m| m.builtin && m.live.is_none())
    }

    /// Invokes a declared plugin agent tool (`kind: "tool"`, `action: toolset_id`, `name: tool_name`).
    pub(super) fn call_plugin_tool(
        &mut self,
        plugin_id: &str,
        toolset_id: &str,
        tool_name: &str,
        input: &brulion_wasm_plugins::ToolCallInput,
        restricted_mode: bool,
    ) -> super::dto::PluginToolCallOutcome {
        let started = Instant::now();
        self.begin_call();

        let run_id = match self.runnable_id(plugin_id) {
            Ok(id) => id,
            Err(denied) => {
                return super::dto::PluginToolCallOutcome {
                    ok: false,
                    plugin_id: plugin_id.trim().to_owned(),
                    toolset_id: toolset_id.to_owned(),
                    tool_name: tool_name.to_owned(),
                    generation: 0,
                    output: String::new(),
                    mutated_paths: Vec::new(),
                    elapsed_ms: elapsed_ms_since(started),
                    error: Some(denied.message),
                };
            }
        };
        if !self.allowed_under_restricted_mode(&run_id, restricted_mode) {
            return super::dto::PluginToolCallOutcome {
                ok: false,
                plugin_id: run_id,
                toolset_id: toolset_id.to_owned(),
                tool_name: tool_name.to_owned(),
                generation: 0,
                output: String::new(),
                mutated_paths: Vec::new(),
                elapsed_ms: elapsed_ms_since(started),
                error: Some("Restricted Mode blocks non-built-in plugin tools.".to_owned()),
            };
        }
        let generation = self.wasm_engine.generation_of(&run_id).unwrap_or(0);
        let result = self
            .wasm_engine
            .run_tool(&run_id, toolset_id, tool_name, input);
        let mutated_paths = self.capture.borrow().mutated_paths.clone();
        if result.ok() {
            let output = format_variant_output(&result.value);
            super::dto::PluginToolCallOutcome {
                ok: true,
                plugin_id: run_id,
                toolset_id: toolset_id.to_owned(),
                tool_name: tool_name.to_owned(),
                generation,
                output,
                mutated_paths,
                elapsed_ms: elapsed_ms_since(started),
                error: None,
            }
        } else {
            let err = if result.error.trim().is_empty() {
                format!(
                    "plugin tool `{run_id}:{tool_name}` failed ({})",
                    result.status.name()
                )
            } else {
                result.error
            };
            super::dto::PluginToolCallOutcome {
                ok: false,
                plugin_id: run_id,
                toolset_id: toolset_id.to_owned(),
                tool_name: tool_name.to_owned(),
                generation,
                output: String::new(),
                mutated_paths,
                elapsed_ms: elapsed_ms_since(started),
                error: Some(err),
            }
        }
    }

    /// Invokes a declared pure capability seam (`kind: "seam"`, `action: seam`, `name: key`).
    pub(super) fn run_seam(
        &mut self,
        plugin_id: &str,
        seam: &str,
        key: &str,
        params: JsonValue,
        restricted_mode: bool,
    ) -> super::dto::PluginSeamCallOutcome {
        let started = Instant::now();
        self.begin_call();

        let run_id = match self.runnable_id(plugin_id) {
            Ok(id) => id,
            Err(denied) => {
                return super::dto::PluginSeamCallOutcome {
                    ok: false,
                    plugin_id: plugin_id.trim().to_owned(),
                    seam: seam.to_owned(),
                    key: key.to_owned(),
                    generation: 0,
                    value: JsonValue::Null,
                    elapsed_ms: elapsed_ms_since(started),
                    error: Some(denied.message),
                };
            }
        };
        if !self.allowed_under_restricted_mode(&run_id, restricted_mode) {
            return super::dto::PluginSeamCallOutcome {
                ok: false,
                plugin_id: run_id,
                seam: seam.to_owned(),
                key: key.to_owned(),
                generation: 0,
                value: JsonValue::Null,
                elapsed_ms: elapsed_ms_since(started),
                error: Some("Restricted Mode blocks non-built-in plugin seams.".to_owned()),
            };
        }
        let generation = self.wasm_engine.generation_of(&run_id).unwrap_or(0);
        let result = self.wasm_engine.run_seam(&run_id, seam, key, params, None);
        if result.ok() {
            let value = brulion_wasm_plugins::variant_to_json(&result.value);
            super::dto::PluginSeamCallOutcome {
                ok: true,
                plugin_id: run_id,
                seam: seam.to_owned(),
                key: key.to_owned(),
                generation,
                value,
                elapsed_ms: elapsed_ms_since(started),
                error: None,
            }
        } else {
            let err = if result.error.trim().is_empty() {
                format!(
                    "plugin seam `{run_id}:{seam}:{key}` failed ({})",
                    result.status.name()
                )
            } else {
                result.error
            };
            super::dto::PluginSeamCallOutcome {
                ok: false,
                plugin_id: run_id,
                seam: seam.to_owned(),
                key: key.to_owned(),
                generation,
                value: JsonValue::Null,
                elapsed_ms: elapsed_ms_since(started),
                error: Some(err),
            }
        }
    }

    /// Collects, sanitizes, and caps untrusted-fenced `prompt-sections` from eligible loaded plugins.
    pub(super) fn collect_prompt_sections(
        &mut self,
        allowed_keys: Option<&[String]>,
        input: &brulion_wasm_plugins::PromptSectionInput,
        restricted_mode: bool,
    ) -> super::dto::PromptSectionsCollectOutcome {
        let mut providers = self.wasm_engine.seam_providers("prompt-sections");
        providers.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.key.cmp(&b.2.key)));

        let params = serde_json::to_value(input).unwrap_or(JsonValue::Null);
        let mut raw_sections = Vec::new();
        let mut warnings = Vec::new();
        let mut events = Vec::new();

        for (plugin_id, generation, seam) in providers {
            if !self.allowed_under_restricted_mode(&plugin_id, restricted_mode) {
                continue;
            }
            let full_key = format!("{plugin_id}:{}", seam.key);
            if let Some(allowed) = allowed_keys
                && !allowed.is_empty()
                && !allowed.iter().any(|k| k == &full_key || k == &seam.key)
            {
                continue;
            }
            let started = Instant::now();
            self.begin_call();
            let call = self.wasm_engine.run_seam(
                &plugin_id,
                "prompt-sections",
                &seam.key,
                params.clone(),
                None,
            );
            let elapsed_ms = elapsed_ms_since(started);
            if !call.ok() {
                let msg = format!(
                    "{plugin_id}: prompt-sections `{}` failed ({}): {}",
                    seam.key,
                    call.status.name(),
                    call.error
                );
                warnings.push(msg.clone());
                events.push(brulion_wasm_plugins::MiddlewareAuditEvent {
                    plugin_id,
                    generation,
                    stage: "prompt-section".to_owned(),
                    outcome: "warning".to_owned(),
                    summary: brulion_wasm_plugins::sanitize_audit_summary(&msg),
                    tool_name: None,
                    elapsed_ms,
                });
                continue;
            }
            let val = brulion_wasm_plugins::variant_to_json(&call.value);
            match brulion_wasm_plugins::parse_prompt_section_output(&plugin_id, &seam.key, &val) {
                Ok(sec) => {
                    if !sec.markdown.trim().is_empty() {
                        let summary = format!(
                            "injected prompt section `{}` ({} bytes{})",
                            seam.key,
                            sec.markdown.len(),
                            if sec.truncated { ", truncated" } else { "" }
                        );
                        events.push(brulion_wasm_plugins::MiddlewareAuditEvent {
                            plugin_id: plugin_id.clone(),
                            generation,
                            stage: "prompt-section".to_owned(),
                            outcome: "applied".to_owned(),
                            summary: brulion_wasm_plugins::sanitize_audit_summary(&summary),
                            tool_name: None,
                            elapsed_ms,
                        });
                    }
                    raw_sections.push(sec);
                }
                Err(err) => {
                    warnings.push(err.clone());
                    events.push(brulion_wasm_plugins::MiddlewareAuditEvent {
                        plugin_id,
                        generation,
                        stage: "prompt-section".to_owned(),
                        outcome: "warning".to_owned(),
                        summary: brulion_wasm_plugins::sanitize_audit_summary(&err),
                        tool_name: None,
                        elapsed_ms,
                    });
                }
            }
        }

        let (sections, mut cap_warnings) = brulion_wasm_plugins::cap_prompt_sections(raw_sections);
        warnings.append(&mut cap_warnings);
        super::dto::PromptSectionsCollectOutcome {
            sections,
            warnings,
            events,
        }
    }

    /// Executes a Stage 4 bounded waterfall middleware stage across loaded plugins.
    pub(super) fn run_middleware(
        &mut self,
        request: &super::dto::MiddlewareRunRequest,
        restricted_mode: bool,
    ) -> super::dto::MiddlewareRunOutcome {
        self.begin_call();
        // Under Restricted Mode, skip non-built-in middleware cleanly (built-in plugins do not
        // currently register middleware, so this fails safely while honoring host security gates).
        if restricted_mode {
            return match request {
                super::dto::MiddlewareRunRequest::AgentPreStep(input) => {
                    super::dto::MiddlewareRunOutcome::AgentPreStep(
                        brulion_wasm_plugins::AgentPreStepResult {
                            user_prompt: input.user_prompt.clone(),
                            notes_access: input.notes_access,
                            ..brulion_wasm_plugins::AgentPreStepResult::default()
                        },
                    )
                }
                super::dto::MiddlewareRunRequest::ToolsPreExecute(input) => {
                    // Enforce host security gates even when middleware is suppressed.
                    let (allowed, deny_code, deny_reason) =
                        if input.tool_source == "plugin" && !input.notes_access {
                            (
                                false,
                                Some("notes_access_denied".to_owned()),
                                Some(format!(
                                    "tool `{}` blocked: notesAccess is disabled for this thread",
                                    input.tool_name
                                )),
                            )
                        } else if input.read_only && input.mutates {
                            (
                                false,
                                Some("read_only".to_owned()),
                                Some(format!(
                                    "mutating tool `{}` blocked: session is read-only",
                                    input.tool_name
                                )),
                            )
                        } else {
                            (true, None, None)
                        };
                    super::dto::MiddlewareRunOutcome::ToolsPreExecute(
                        brulion_wasm_plugins::ToolsPreExecuteResult {
                            allowed,
                            deny_code,
                            deny_reason,
                            annotations: Vec::new(),
                            args: input.args.clone(),
                            requires_user_confirmation: input.requires_user_confirmation,
                            warnings: Vec::new(),
                            events: Vec::new(),
                        },
                    )
                }
                super::dto::MiddlewareRunRequest::ToolsPostExecute(input) => {
                    let (cut, truncated) = brulion_wasm_plugins::cut_utf8(
                        &input.output,
                        brulion_wasm_plugins::MAX_TOOL_OUTPUT_BYTES,
                    );
                    super::dto::MiddlewareRunOutcome::ToolsPostExecute(
                        brulion_wasm_plugins::ToolsPostExecuteResult {
                            output: cut.to_owned(),
                            truncated: input.truncated || truncated,
                            ..brulion_wasm_plugins::ToolsPostExecuteResult::default()
                        },
                    )
                }
                super::dto::MiddlewareRunRequest::AgentTurnStopping(_) => {
                    super::dto::MiddlewareRunOutcome::AgentTurnStopping(
                        brulion_wasm_plugins::AgentTurnStoppingResult::default(),
                    )
                }
            };
        }

        match request {
            super::dto::MiddlewareRunRequest::AgentPreStep(input) => {
                super::dto::MiddlewareRunOutcome::AgentPreStep(
                    brulion_wasm_plugins::run_agent_pre_step(&self.wasm_engine, input),
                )
            }
            super::dto::MiddlewareRunRequest::ToolsPreExecute(input) => {
                super::dto::MiddlewareRunOutcome::ToolsPreExecute(
                    brulion_wasm_plugins::run_tools_pre_execute(&self.wasm_engine, input),
                )
            }
            super::dto::MiddlewareRunRequest::ToolsPostExecute(input) => {
                super::dto::MiddlewareRunOutcome::ToolsPostExecute(
                    brulion_wasm_plugins::run_tools_post_execute(&self.wasm_engine, input),
                )
            }
            super::dto::MiddlewareRunRequest::AgentTurnStopping(input) => {
                super::dto::MiddlewareRunOutcome::AgentTurnStopping(
                    brulion_wasm_plugins::run_agent_turn_stopping(&self.wasm_engine, input),
                )
            }
        }
    }
}

/// The calls of the tests that wait for no model.
#[cfg(test)]
impl VmSession {
    pub(super) fn dispatch_action(
        &mut self,
        extension_id: &str,
        requested_view: Option<&str>,
        action_id: &str,
        payload: Option<&JsonValue>,
        form_state: Option<&JsonValue>,
    ) -> ExtActionResultDto {
        match self.start_action(extension_id, requested_view, action_id, payload, form_state) {
            CallStep::Done(CallDone::Action(result)) => *result,
            other => panic!("the action did not end: {other:?}"),
        }
    }

    pub(super) fn run_command(
        &mut self,
        extension_id: &str,
        command_id: &str,
        args: Option<&JsonValue>,
    ) -> ExtCommandResultDto {
        match self.start_command(extension_id, command_id, args, None) {
            CallStep::Done(CallDone::Command(result)) => *result,
            other => panic!("the command did not end: {other:?}"),
        }
    }

    pub(super) fn answer_suspended_question(
        &mut self,
        call_id: i64,
        is_wasm: bool,
        cancelled: bool,
        answer: Option<&JsonValue>,
    ) -> ExtCommandResultDto {
        match self.answer_question(call_id, is_wasm, cancelled, answer) {
            CallStep::Done(CallDone::Command(result)) => *result,
            other => panic!("the call did not end: {other:?}"),
        }
    }
}
