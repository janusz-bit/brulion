//! Luau and WASM extension lifecycle, approvals, contributions, views, commands, and macros.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_notebook::build_index;
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault};
use brulion_wasm_plugins::{
    WasmEngine, WasmLimits, WasmPlugin, is_wasm_plugin_folder, is_wasm_plugin_page,
};
use serde_json::Value as JsonValue;

use crate::device_store::SaveTrigger;
use crate::ext_overlay::one_line_label;
use crate::ext_registry::{
    builtin_extension_title, canonical_extension_id, is_extension_enabled_for_vault,
    set_extension_enabled_state,
};
use crate::extensions_m9b::{ExtensionApproval, verify_extension_approval};
use crate::gym::log_gym_set;
use crate::methods::rpc_method;
use crate::protocol::{
    ExtensionIdParams, ExtensionSaveSourceParams, ExtensionsListResult, ExtensionsRunCommandParams,
    ExtensionsRunCommandResult, ExtensionsToggleParams, ExtensionsToggleResult, RpcError,
    ShellEvent, ToastTone, UiLanguage, VaultChangeReason,
};
use crate::settings_parity_m7::{
    get_extension_source, list_customized_builtins, restore_builtin_extension,
    save_extension_source,
};
use crate::store_file::with_newest;
use crate::views::{build_extensions_list, builtin_commands};

use super::*;

/// A WASM extension whose command is to run, and what its compiled module is cached by.
pub(super) struct CommandPlugin {
    plugin: WasmPlugin,
    hash: String,
}

/// The built-in extension `id` as its compiled plugin; `None` when this build carries none.
pub(super) fn builtin_command_plugin(
    id: &str,
    title: &str,
) -> Option<Result<CommandPlugin, String>> {
    let mut plugin = brulion_wasm_plugins::builtin_wasm_plugin(id)?;
    let hash = crate::ext_overlay::builtin_module_hash(id, &plugin);
    plugin.name = title.to_owned();
    if plugin.data.is_empty() {
        plugin.data = brulion_extensions::builtin::builtin_extension(id).data;
    }
    Some(Ok(CommandPlugin { plugin, hash }))
}

impl AppShell {
    /// Persisted per-extension enabled/disabled overrides (for browser WASM snapshots and native
    /// host adapters).
    pub fn extension_enabled_snapshot(&self) -> BTreeMap<String, bool> {
        self.extension_enabled
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect()
    }

    /// Whether the extension `id` of `extensions.list` is switched on for the open notebook.
    pub fn is_extension_enabled(&self, id: &str) -> bool {
        is_extension_enabled_for_vault(
            &self.extension_enabled,
            self.open.as_ref().map(|o| o.vault.root_path()),
            id,
            self.open.as_ref().map(|o| &o.index),
        )
    }

    /// Restore persisted per-extension enabled/disabled overrides (e.g. from a browser WASM
    /// snapshot or native `shell-state.json`).
    pub fn restore_extension_enabled(&mut self, map: BTreeMap<String, bool>) {
        self.extension_enabled.clear();
        for (id, enabled) in map {
            let trimmed = id.trim();
            if !trimmed.is_empty() {
                self.extension_enabled.insert(trimmed.to_owned(), enabled);
            }
        }
    }

    pub(super) fn extensions_list_result(&mut self) -> ExtensionsListResult {
        let fs = Arc::clone(&self.fs);
        let customized = {
            let vault = self.open.as_ref().map(|o| &o.vault);
            list_customized_builtins(fs.as_ref(), vault)
        };
        let lang = self.settings.language;
        let dark = self.settings.dark;
        match self.open.as_mut() {
            Some(open) => {
                let root = open.vault.root_path().to_string();
                build_extensions_list(
                    fs.as_ref(),
                    Some(&root),
                    Some(&mut open.vault),
                    Some(&open.index),
                    &self.extension_enabled,
                    &customized,
                    &mut self.ext_runtime,
                    lang,
                    dark,
                )
            }
            None => build_extensions_list(
                fs.as_ref(),
                None,
                None,
                None,
                &self.extension_enabled,
                &customized,
                &mut self.ext_runtime,
                lang,
                dark,
            ),
        }
    }

    /// Switches the extension `id` of `extensions.list` on or off, without a word to the user.
    pub(super) fn switch_extension(
        &mut self,
        id: &str,
        enabled: bool,
    ) -> Result<crate::protocol::ExtensionSummary, RpcError> {
        let list = self.extensions_list_result();
        let wanted = canonical_extension_id(id);
        let mut found = list
            .extensions
            .into_iter()
            .find(|ext| ext.id == id || ext.id == wanted)
            .ok_or_else(|| RpcError::not_found(format!("Extension not found: {id}")))?;

        let vault_root = self.open.as_ref().map(|o| o.vault.root_path().to_string());
        set_extension_enabled_state(
            &mut self.extension_enabled,
            vault_root.as_deref(),
            &found.id,
            enabled,
        );
        found.enabled = enabled;
        self.bump_state_revision();
        let rev = self.ext_runtime.bump_revision();
        self.emit(ShellEvent::ExtensionsChanged { revision: rev });
        self.emit_theme_changed();
        Ok(found)
    }

    pub(super) fn extensions_toggle(
        &mut self,
        params: &ExtensionsToggleParams,
    ) -> Result<ExtensionsToggleResult, RpcError> {
        let found = self.switch_extension(&params.id, params.enabled)?;
        let toast_id = self.next_id("toast");
        let message = match (params.enabled, self.settings.language) {
            (true, UiLanguage::Pl) => format!("Włączono rozszerzenie {}", found.name),
            (false, UiLanguage::Pl) => format!("Wyłączono rozszerzenie {}", found.name),
            (true, UiLanguage::En) => format!("Enabled extension {}", found.name),
            (false, UiLanguage::En) => format!("Disabled extension {}", found.name),
            (true, UiLanguage::De) => format!("Erweiterung {} aktiviert", found.name),
            (false, UiLanguage::De) => format!("Erweiterung {} deaktiviert", found.name),
        };
        self.emit(ShellEvent::Toast {
            id: toast_id,
            message,
            tone: Some(ToastTone::Neutral),
            action_label: None,
            action_command_id: None,
        });

        Ok(ExtensionsToggleResult { extension: found })
    }

    /// `extensions.approveVersion`: approves the version of `expectedHash` and, with `enable`,
    /// switches the extension on when that is still the version on disk.
    pub(super) fn extensions_approve_version_impl(
        &mut self,
        params: &crate::protocol::ExtensionApproveVersionParams,
    ) -> Result<crate::protocol::ExtensionApproveVersionResult, RpcError> {
        let root = self
            .open
            .as_ref()
            .map(|o| o.vault.root_path().to_owned())
            .ok_or_else(RpcError::vault_not_open)?;
        let lang = self.settings.language;
        let now_ms = self.clock.now_utc_ms();
        // From here on by its id in `extensions.list`: what is approved is what is switched on.
        let mut params = params.clone();
        let mut title = params.id.clone();
        if let Some((id, name)) = crate::extensions_m9b::resolve_extension(
            self.fs.as_ref(),
            &root,
            self.open.as_ref().map(|o| &o.index),
            &params,
            lang,
        )? {
            title = one_line_label(&name, &id);
            params.id = id;
        }
        let approved = with_newest(|| {
            crate::extensions_m9b::extensions_approve_version(
                self.fs.as_ref(),
                &root,
                self.open.as_ref().map(|o| &o.index),
                &params,
                lang,
                now_ms,
            )
        })?;
        if approved.outcome != "ok" || params.enable != Some(true) {
            let rev = self.ext_runtime.bump_revision();
            self.emit(ShellEvent::ExtensionsChanged { revision: rev });
            self.emit_theme_changed();
            return Ok(approved);
        }

        // The version that was shown, and no other: what is on disk now is compared once more.
        let still_approved = crate::extensions_m9b::is_version_on_disk(
            self.fs.as_ref(),
            &root,
            self.open.as_ref().map(|o| &o.index),
            &params,
            lang,
        );
        let switched = if still_approved {
            self.switch_extension(&params.id, true).map(|_| ())
        } else {
            Ok(())
        };
        if !still_approved || switched.is_err() {
            let rev = self.ext_runtime.bump_revision();
            self.emit(ShellEvent::ExtensionsChanged { revision: rev });
        }
        Ok(crate::extensions_m9b::approved_and_enabled(
            approved,
            &title,
            still_approved,
            switched,
            lang,
        ))
    }

    pub(super) fn extension_contributions(
        &mut self,
        params: &crate::protocol::ExtensionContributionsParams,
    ) -> crate::protocol::ExtensionContributionsResult {
        let overlay = self.current_extension_overlay(self.settings.dark);
        let lang = self.settings.language;
        let ext_runtime = &self.ext_runtime;
        crate::extensions_m9b::extensions_contributions(
            &self.extension_enabled,
            self.open.as_ref().map(|o| o.vault.root_path()),
            &|extension, command| {
                builtin_commands(ext_runtime, extension, lang)
                    .iter()
                    .any(|c| c.id == command)
            },
            &overlay.contributions,
            params,
            lang,
            ext_runtime
                .revision()
                .saturating_add(self.ext_question_serial),
        )
    }

    /// Runs an item the extensions have in the app's places now; one that is not there (any more)
    /// is an error.
    pub(super) fn extensions_activate_contribution_impl(
        &mut self,
        params: &crate::protocol::ExtensionActivateContributionParams,
    ) -> Result<crate::protocol::ExtensionActivateContributionResult, RpcError> {
        let done =
            |ok: bool, message: String| crate::protocol::ExtensionActivateContributionResult {
                ok,
                message,
                open_destination: None,
                open_page_id: None,
                insert_text: None,
                question: None,
            };
        let lang = self.settings.language;
        let extension = canonical_extension_id(&params.extension);
        let item = self
            .extension_contributions(&crate::protocol::ExtensionContributionsParams::default())
            .items
            .into_iter()
            .find(|c| {
                (c.extension == params.extension || c.extension == extension) && c.id == params.id
            });
        let Some(item) = item else {
            let switched_off = self
                .extensions_list_result()
                .extensions
                .iter()
                .any(|e| (e.id == params.extension || e.id == extension) && !e.enabled);
            if switched_off {
                return Ok(done(
                    false,
                    crate::extensions_m9b::extension_disabled_message(&params.extension, lang),
                ));
            }
            return Err(RpcError::not_found(match lang {
                UiLanguage::Pl => format!("Nie ma polecenia „{}/{}”.", extension, params.id),
                UiLanguage::De => {
                    format!("Den Befehl „{}/{}“ gibt es nicht.", extension, params.id)
                }
                UiLanguage::En => format!("There is no command “{}/{}”.", extension, params.id),
            }));
        };
        let ran = |run: ExtensionsRunCommandResult| {
            crate::protocol::ExtensionActivateContributionResult {
                question: run.question,
                ..done(run.ok, run.message)
            }
        };
        let target = item.target.clone().unwrap_or_default();
        Ok(match item.action_kind.as_deref() {
            Some("command") => {
                // What the item's place gives its command: the block, the selection, the tree's
                // row, the share (docs/EXTENSIONS.md "Items of the UI").
                let context = crate::ext_command::CommandContext::for_item(&item.slot, params);
                ran(self.run_extension_command(
                    &item.extension,
                    if target.is_empty() { &item.id } else { &target },
                    &context,
                    self.clock.now_local(),
                    Vec::new(),
                )?)
            }
            Some("app") => ran(self.run_gym_set_item(Vec::new())?),
            Some("view") => crate::protocol::ExtensionActivateContributionResult {
                open_destination: Some(format!(
                    "extension:{}:{}",
                    item.extension,
                    if target.is_empty() { "main" } else { &target }
                )),
                ..done(true, item.label)
            },
            Some("page") => crate::protocol::ExtensionActivateContributionResult {
                open_page_id: item.target,
                ..done(true, item.label)
            },
            Some("insert") => crate::protocol::ExtensionActivateContributionResult {
                insert_text: item.target,
                ..done(true, item.label)
            },
            // (`run`, a command of the palette, is the window's to run; a text does nothing.)
            _ => done(
                false,
                match lang {
                    UiLanguage::Pl => format!("„{}” nie da się tu uruchomić.", item.label),
                    UiLanguage::De => {
                        format!("„{}“ kann hier nicht ausgeführt werden.", item.label)
                    }
                    UiLanguage::En => format!("“{}” cannot be run here.", item.label),
                },
            ),
        })
    }

    /// The Gym's item "Log workout set" with the answers it has so far: its next question, or the
    /// set written into today's journal.
    pub(super) fn run_gym_set_item(
        &mut self,
        answered: Vec<crate::ext_command::AnsweredQuestion>,
    ) -> Result<ExtensionsRunCommandResult, RpcError> {
        const EXTENSION: &str = "silownia";
        let lang = self.settings.language;
        let ctx = self.planning_context();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let vault_root = open.vault.root_path().to_string();
        if !is_extension_enabled_for_vault(
            &self.extension_enabled,
            Some(&vault_root),
            EXTENSION,
            Some(&open.index),
        ) {
            return Ok(ExtensionsRunCommandResult {
                ok: false,
                message: crate::extensions_m9b::extension_disabled_message(EXTENSION, lang),
                question: None,
            });
        }
        let (unit, exercises) =
            crate::gym::own_exercises(&mut open.vault, &open.index, ctx.now_local.date());
        self.open_notes()?.check_day(ctx.now_local.date())?;
        let answers: Vec<&JsonValue> = answered.iter().map(|a| &a.answer).collect();
        let set = match crate::gym_set_item::next(&exercises, unit, &answers, lang)? {
            crate::gym_set_item::Step::Ask(question) => {
                self.ext_question_serial = self.ext_question_serial.saturating_add(1);
                let waiting = crate::ext_command::pending(
                    crate::ext_command::Asker::GymSet,
                    self.ext_question_serial,
                    &vault_root,
                    EXTENSION,
                    "",
                    &crate::ext_command::CommandContext::default(),
                    ctx.now_local,
                    answered,
                    question,
                );
                let question = crate::ext_command::question_dto(
                    &waiting,
                    &builtin_extension_title(EXTENSION, lang),
                );
                self.ext_waiting_command = Some(waiting);
                return Ok(ExtensionsRunCommandResult {
                    ok: true,
                    message: String::new(),
                    question: Some(question),
                });
            }
            crate::gym_set_item::Step::Log(set) => set,
        };
        log_gym_set(&mut self.open_notes()?, &set, &ctx)?;
        self.emit(ShellEvent::VaultChanged {
            vault_path: vault_root,
            reason: VaultChangeReason::Journal,
        });
        Ok(ExtensionsRunCommandResult {
            ok: true,
            message: crate::gym_set_item::logged(
                &set.exercise,
                &crate::gym::format_set_fragment(&set, unit, lang),
                lang,
            ),
            question: None,
        })
    }

    pub(super) fn extensions_render_view_impl(
        &mut self,
        params: &crate::protocol::ExtensionSandboxRenderViewParams,
    ) -> crate::protocol::ExtensionSandboxRenderViewResult {
        // Run real compiled WASM plugins (`wasm:<rel_path>`) and explicit built-in plugin views
        // (e.g. `nawyki/dzien`, `silownia/progress` from ```view blocks and Inspector panels) in
        // `wasmi` identically on Desktop, Android, and Browser WASM!
        let ext_id_trimmed = params.extension_id.trim();
        let explicit_view = params
            .view_id
            .as_deref()
            .map(str::trim)
            .is_some_and(|v| !v.is_empty() && v != "main");
        let is_builtin_wasm = explicit_view
            && brulion_wasm_plugins::builtin_wasm_plugin(
                crate::ext_registry::canonical_extension_id(ext_id_trimmed),
            )
            .is_some();
        if ext_id_trimmed.starts_with("wasm:") || is_builtin_wasm {
            let fs = Arc::clone(&self.fs);
            let clock = Arc::clone(&self.clock);
            let time_zone = self.time_zone.clone();
            let lang = self.settings.language;
            let rendered = if let Some(open) = self.open.as_mut() {
                let root = open.vault.root_path().to_string();
                self.ext_runtime
                    .render_wasm_view(
                        fs,
                        clock,
                        time_zone,
                        &root,
                        &mut open.vault,
                        &mut open.index,
                        &self.extension_enabled,
                        params,
                        lang,
                    )
                    .map(|(res, mutated)| (res, mutated, root))
            } else {
                None
            };
            if let Some((res, mutated, vault_path)) = rendered {
                if mutated {
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                }
                return res;
            }
        }
        let item = params
            .action
            .as_deref()
            .and_then(|a| crate::extensions_m9b::sandbox_action_item(&params.extension_id, a));
        let ran = item.map(|id| {
            self.extensions_activate_contribution_impl(
                &crate::protocol::ExtensionActivateContributionParams {
                    extension: params.extension_id.clone(),
                    id: id.to_owned(),
                    ..Default::default()
                },
            )
            .unwrap_or_else(|error| {
                crate::protocol::ExtensionActivateContributionResult {
                    ok: false,
                    message: error.message,
                    open_destination: None,
                    open_page_id: None,
                    insert_text: None,
                    question: None,
                }
            })
        });
        let vault_root = self.open.as_ref().map(|o| o.vault.root_path());
        let index = self.open.as_ref().map(|o| &o.index);
        let date = self.clock.now_local().date();
        crate::extensions_m9b::extensions_sandbox_render_view(
            &self.extension_enabled,
            vault_root,
            index,
            params,
            ran,
            self.settings.language,
            date,
        )
    }

    pub(super) fn extensions_run_command(
        &mut self,
        params: &ExtensionsRunCommandParams,
    ) -> Result<ExtensionsRunCommandResult, RpcError> {
        let started = self.clock.now_local();
        let context =
            crate::ext_command::CommandContext::on_page(params.page.as_deref().unwrap_or_default());
        self.run_extension_command(
            &params.extension_id,
            &params.command_id,
            &context,
            started,
            Vec::new(),
        )
    }

    /// Goes on with the command that asked question `params.serial`; an error when none waits
    /// for that answer.
    pub(super) fn answer_waiting_command(
        &mut self,
        params: &crate::protocol::ExtensionAnswerQuestionParams,
    ) -> Result<crate::protocol::ExtensionAnswerQuestionResult, RpcError> {
        let Some(waiting) = self
            .ext_waiting_command
            .take_if(|w| w.serial == params.serial)
        else {
            return Err(RpcError::not_found(match self.settings.language {
                UiLanguage::Pl => "To pytanie nie czeka już na odpowiedź. Nic nie zapisano.",
                UiLanguage::De => {
                    "Diese Frage wartet nicht mehr auf eine Antwort. Nichts wurde gespeichert."
                }
                UiLanguage::En => {
                    "This question is no longer waiting for an answer. Nothing was saved."
                }
            }));
        };
        let ended = |ok: bool, message: String| {
            Ok(crate::protocol::ExtensionAnswerQuestionResult {
                ok,
                message,
                next_question: None,
            })
        };
        if params.cancelled {
            // (Nothing of the command was written yet.)
            return ended(true, String::new());
        }
        let same_notebook = self
            .open
            .as_ref()
            .is_some_and(|o| o.vault.root_path() == waiting.vault_root);
        if !same_notebook {
            return ended(
                false,
                match self.settings.language {
                    UiLanguage::Pl => {
                        "Polecenie przerwane: otwarto inny notatnik. Nic nie zapisano.".to_owned()
                    }
                    UiLanguage::De => "Der Befehl wurde beendet: Ein anderes Notizbuch ist \
                                       geöffnet. Nichts wurde gespeichert."
                        .to_owned(),
                    UiLanguage::En => {
                        "The command ended: another notebook is open. Nothing was saved.".to_owned()
                    }
                },
            );
        }
        let answer = if let Some(choice) = &params.choice {
            JsonValue::String(choice.clone())
        } else if let Some(text) = &params.text {
            JsonValue::String(text.clone())
        } else if let Some(form) = &params.form_values {
            JsonValue::Object(form.clone())
        } else {
            JsonValue::Null
        };
        let answered = waiting.answered_with(answer);
        let run = match waiting.asker {
            crate::ext_command::Asker::Plugin => self.run_extension_command(
                &waiting.extension_id,
                &waiting.command_id,
                &waiting.context,
                waiting.started,
                answered,
            )?,
            crate::ext_command::Asker::GymSet => self.run_gym_set_item(answered)?,
        };
        Ok(crate::protocol::ExtensionAnswerQuestionResult {
            ok: run.ok,
            message: run.message,
            next_question: run.question,
        })
    }

    /// Runs a command of a built-in extension or of a WASM plugin note, with the questions it
    /// asked so far answered from `answered` (`crate::ext_command`). Luau from the notebook has
    /// no engine here: the desktop and Android apps run it in their VM, the browser edition says
    /// it cannot.
    pub(super) fn run_extension_command(
        &mut self,
        extension_id: &str,
        command_id: &str,
        context: &crate::ext_command::CommandContext,
        started: jiff::civil::DateTime,
        answered: Vec<crate::ext_command::AnsweredQuestion>,
    ) -> Result<ExtensionsRunCommandResult, RpcError> {
        let refused = |message: String| {
            Ok(ExtensionsRunCommandResult {
                ok: false,
                message,
                question: None,
            })
        };
        let lang = self.settings.language;
        let wanted = canonical_extension_id(extension_id);

        // User WASM plugin notes (`wasm:<rel_path>`) are verified once directly against disk so
        // companion `.wasm` binaries are read at most once and executed from the exact verified
        // byte buffer (preventing double-read TOCTOU).
        if let Some(rel_path) = wanted.strip_prefix("wasm:") {
            let (vault_root, ext_name, enabled) = {
                let Some(open) = self.open.as_ref() else {
                    return Err(RpcError::not_found(format!(
                        "Extension not found: {extension_id}"
                    )));
                };
                let Some(note) = open.index.note(rel_path) else {
                    return Err(RpcError::not_found(format!(
                        "Extension not found: {extension_id}"
                    )));
                };
                let content_arc = open.index.content(rel_path);
                let content = content_arc.as_deref().unwrap_or("");
                if !is_wasm_plugin_folder(rel_path) || !is_wasm_plugin_page(rel_path, note, content)
                {
                    return Err(RpcError::not_found(format!(
                        "Extension not found: {extension_id}"
                    )));
                }
                let root = open.vault.root_path().to_string();
                let enabled = is_extension_enabled_for_vault(
                    &self.extension_enabled,
                    Some(&root),
                    wanted,
                    Some(&open.index),
                );
                let title = paths::page_title(&paths::normalize(rel_path)).to_string();
                (root, title, enabled)
            };
            if !enabled {
                return refused(match lang {
                    UiLanguage::Pl => format!("Rozszerzenie {ext_name} jest wyłączone"),
                    UiLanguage::En => format!("Extension {ext_name} is disabled"),
                    UiLanguage::De => format!("Erweiterung {ext_name} ist deaktiviert"),
                });
            }
            let approval = {
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                verify_extension_approval(
                    self.fs.as_ref(),
                    &vault_root,
                    rel_path,
                    Some(&open.index),
                )
            };
            let approved = match approval {
                ExtensionApproval::Approved(approved) => approved,
                ExtensionApproval::NotApproved => {
                    return refused(match lang {
                        UiLanguage::Pl => {
                            format!(
                                "Wtyczka „{ext_name}” wymaga zatwierdzenia przed uruchomieniem."
                            )
                        }
                        UiLanguage::De => {
                            format!("Plugin „{ext_name}“ muss vor der Ausführung genehmigt werden.")
                        }
                        UiLanguage::En => {
                            format!("Plugin \"{ext_name}\" requires approval before running.")
                        }
                    });
                }
                ExtensionApproval::Blocked(err) => return refused(err),
            };
            let (wp, bytes, hash) = match approved.into_verified_wasm() {
                Ok(verified) => verified,
                Err(message) => return refused(message),
            };
            let display_name = wp.title.clone();
            let plugin = WasmPlugin::new(format!("wasm:{rel_path}"), bytes)
                .permissions(wp.permissions)
                .named(wp.title);
            return self.run_wasm_command(
                CommandPlugin { plugin, hash },
                &display_name,
                command_id,
                context,
                started,
                answered,
            );
        }

        let list = self.extensions_list_result();
        let ext = list
            .extensions
            .into_iter()
            .find(|e| e.id == extension_id || e.id == wanted)
            .ok_or_else(|| RpcError::not_found(format!("Extension not found: {extension_id}")))?;

        if !ext.enabled {
            return refused(match lang {
                UiLanguage::Pl => format!("Rozszerzenie {} jest wyłączone", ext.name),
                UiLanguage::En => format!("Extension {} is disabled", ext.name),
                UiLanguage::De => format!("Erweiterung {} ist deaktiviert", ext.name),
            });
        }
        let plugin = if ext.built_in {
            builtin_command_plugin(&ext.id, &ext.name)
        } else {
            None
        };
        let Some(plugin) = plugin else {
            return refused(match lang {
                UiLanguage::Pl => format!(
                    "„{}” to kod Luau: działa w aplikacji na komputer i Androida, nie tutaj.",
                    ext.name
                ),
                UiLanguage::De => format!(
                    "„{}“ ist Luau-Code: Er läuft in der Desktop- und Android-App, nicht hier.",
                    ext.name
                ),
                UiLanguage::En => format!(
                    "“{}” is Luau code: it runs in the desktop and Android apps, not here.",
                    ext.name
                ),
            });
        };
        let plugin = match plugin {
            Ok(plugin) => plugin,
            Err(message) => return refused(message),
        };
        self.run_wasm_command(plugin, &ext.name, command_id, context, started, answered)
    }

    /// Executes a command of a WASM extension inside `wasmi`, identically on native hosts
    /// (`StdFs`) and in the browser (`MemFs`). What it writes reaches the notebook once it has
    /// ended, not before.
    pub(super) fn run_wasm_command(
        &mut self,
        command_plugin: CommandPlugin,
        ext_name: &str,
        command_id: &str,
        context: &crate::ext_command::CommandContext,
        started: jiff::civil::DateTime,
        answered: Vec<crate::ext_command::AnsweredQuestion>,
    ) -> Result<ExtensionsRunCommandResult, RpcError> {
        let failed = |message: String| {
            Ok(ExtensionsRunCommandResult {
                ok: false,
                message,
                question: None,
            })
        };
        let lang_code = ui_language_tag(self.settings.language);
        let vault_root = self
            .open
            .as_ref()
            .map(|o| o.vault.root_path().to_string())
            .ok_or_else(RpcError::vault_not_open)?;
        let CommandPlugin { plugin, hash } = command_plugin;
        // The plugin's host writes the open notebook's own history and store.
        let state_dir = self.device_state_dir().unwrap_or_default().to_string();
        let compiled = match self
            .ext_runtime
            .compile_or_cached(&plugin.id, &hash, &plugin.bytes)
        {
            Ok(m) => m,
            Err(err) => return failed(err),
        };

        let mut host_vault = Vault::new(
            &vault_root,
            &state_dir,
            Arc::clone(&self.fs),
            Arc::new(HostVaultClock {
                clock: Arc::clone(&self.clock),
                time_zone: self.time_zone.clone(),
            }),
        );
        host_vault.open().map_err(RpcError::io)?;
        let host_index = build_index(&mut host_vault);
        let options = HostOptions {
            now: Some(Rc::new(move || started)),
            language: lang_code.to_string(),
            ui_language: lang_code.to_string(),
            dry_run: true,
            update_index: true,
            ..HostOptions::default()
        };
        let host = Rc::new(RefCell::new(NotebookHost::new(
            Rc::new(RefCell::new(host_vault)),
            Rc::new(RefCell::new(host_index)),
            options,
        )));
        let logs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        {
            let logs = logs.clone();
            host.borrow_mut().on_log = Some(Box::new(move |_, msg| {
                logs.borrow_mut().push(msg.to_string());
            }));
        }

        let engine = WasmEngine::new();
        engine
            .start_with_engine(
                self.ext_runtime.wasmi_engine().clone(),
                host.clone(),
                WasmLimits::default(),
            )
            .map_err(|e| RpcError::internal(format!("WASM engine failed: {e}")))?;
        let loaded = engine.load_compiled(&plugin, compiled);
        if !loaded.ok() {
            return failed(loaded.error);
        }

        // `ctx.block`: the block on that line of the page as the notebook has it now.
        let block = context
            .block_at
            .as_ref()
            .map(|(path, line)| host.borrow().block_at(path, *line))
            .unwrap_or_default();
        let ctx = context.to_ctx(block);
        let res = match crate::ext_command::run_answering(
            &engine, &plugin.id, command_id, &ctx, &answered,
        ) {
            crate::ext_command::CommandRun::Ended(res) => res,
            crate::ext_command::CommandRun::Changed => {
                return failed(match self.settings.language {
                    UiLanguage::Pl => {
                        "Notatnik zmienił się w trakcie polecenia. Uruchom je jeszcze raz; nic \
                         nie zapisano."
                            .to_owned()
                    }
                    UiLanguage::De => {
                        "Das Notizbuch hat sich während des Befehls geändert. Führe ihn erneut \
                         aus; nichts wurde gespeichert."
                            .to_owned()
                    }
                    UiLanguage::En => "The notebook changed while the command ran. Run it again; \
                                       nothing was saved."
                        .to_owned(),
                });
            }
            crate::ext_command::CommandRun::Asks(question) => {
                self.ext_question_serial = self.ext_question_serial.saturating_add(1);
                let waiting = crate::ext_command::pending(
                    crate::ext_command::Asker::Plugin,
                    self.ext_question_serial,
                    &vault_root,
                    &plugin.id,
                    command_id,
                    context,
                    started,
                    answered,
                    question,
                );
                let question = crate::ext_command::question_dto(&waiting, ext_name);
                self.ext_waiting_command = Some(waiting);
                return Ok(ExtensionsRunCommandResult {
                    ok: true,
                    message: String::new(),
                    question: Some(question),
                });
            }
        };
        if !res.ok() {
            return failed(if res.error.is_empty() {
                format!("Command '{command_id}' failed ({})", res.status.name())
            } else {
                res.error
            });
        }

        let writes = host.borrow().dry_writes().to_vec();
        let mut mutated = false;
        if !writes.is_empty()
            && let Some(open) = self.open.as_mut()
        {
            for w in &writes {
                if open.vault.write_text(&w.path, &w.after, ChangeSource::User) {
                    mutated = true;
                }
            }
            if mutated {
                open.sync_events();
            }
        }
        if mutated {
            self.emit(ShellEvent::VaultChanged {
                vault_path: vault_root,
                reason: VaultChangeReason::Pages,
            });
        }

        let printed = logs.borrow().join(" · ");
        let message = crate::ext_command::result_message(&res.value).unwrap_or_else(|| {
            if !printed.is_empty() {
                return printed;
            }
            match self.settings.language {
                UiLanguage::Pl => format!("Uruchomiono „{command_id}” ({ext_name})"),
                UiLanguage::En => format!("Executed \"{command_id}\" ({ext_name})"),
                UiLanguage::De => format!("„{command_id}“ ({ext_name}) ausgeführt"),
            }
        });
        let toast_id = self.next_id("toast");
        self.emit(ShellEvent::Toast {
            id: toast_id,
            message: message.clone(),
            tone: Some(ToastTone::Success),
            action_label: None,
            action_command_id: None,
        });
        Ok(ExtensionsRunCommandResult {
            ok: true,
            message,
            question: None,
        })
    }

    pub(super) fn dispatch_extensions(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "extensions.list" => {
                let res = self.extensions_list_result();
                reply::<rpc_method::ExtensionsList>(method, res)
            }
            "extensions.toggle" => {
                let p: ExtensionsToggleParams =
                    parse_params::<rpc_method::ExtensionsToggle>(method, params)?;
                reply::<rpc_method::ExtensionsToggle>(method, self.extensions_toggle(&p)?)
            }
            "extensions.runCommand" => {
                let p: ExtensionsRunCommandParams =
                    parse_params::<rpc_method::ExtensionsRunCommand>(method, params)?;
                reply::<rpc_method::ExtensionsRunCommand>(method, self.extensions_run_command(&p)?)
            }
            "extensions.getSource" => {
                let p: ExtensionIdParams =
                    parse_params::<rpc_method::ExtensionsGetSource>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                let vault = self.open.as_mut().map(|o| &mut o.vault);
                reply::<rpc_method::ExtensionsGetSource>(
                    method,
                    get_extension_source(fs.as_ref(), vault, &p.id, lang)?,
                )
            }
            "extensions.saveSource" => {
                let p: ExtensionSaveSourceParams =
                    parse_params::<rpc_method::ExtensionsSaveSource>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                let res = {
                    let vault = self.open.as_mut().map(|o| &mut o.vault);
                    save_extension_source(fs.as_ref(), vault, &p, lang)?
                };
                if let Some(open) = self.open.as_mut() {
                    open.sync_events();
                }
                let rev = self.ext_runtime.bump_revision();
                self.emit(ShellEvent::ExtensionsChanged { revision: rev });
                self.emit_theme_changed();
                reply::<rpc_method::ExtensionsSaveSource>(method, res)
            }
            "extensions.restoreBuiltIn" => {
                let p: ExtensionIdParams =
                    parse_params::<rpc_method::ExtensionsRestoreBuiltIn>(method, params)?;
                let fs = Arc::clone(&self.fs);
                let lang = self.settings.language;
                let res = {
                    let vault = self.open.as_ref().map(|o| &o.vault);
                    restore_builtin_extension(fs.as_ref(), vault, &p.id, lang)?
                };
                let rev = self.ext_runtime.bump_revision();
                self.emit(ShellEvent::ExtensionsChanged { revision: rev });
                self.emit_theme_changed();
                reply::<rpc_method::ExtensionsRestoreBuiltIn>(method, res)
            }
            "macros.list" => {
                let root = self.open.as_ref().map(|o| o.vault.root_path().to_owned());
                reply::<rpc_method::MacrosList>(
                    method,
                    crate::extensions_m9b::macros_list(
                        self.fs.as_ref(),
                        root.as_deref(),
                        self.settings.language,
                    ),
                )
            }
            "macros.save" => {
                let p: crate::protocol::MacrosSaveParams =
                    parse_params::<rpc_method::MacrosSave>(method, params)?;
                let root = self
                    .open
                    .as_ref()
                    .map(|o| o.vault.root_path().to_owned())
                    .ok_or_else(RpcError::vault_not_open)?;
                let now_ms = self.clock.now_utc_ms();
                reply::<rpc_method::MacrosSave>(
                    method,
                    with_newest(|| {
                        crate::extensions_m9b::macros_save(
                            self.fs.as_ref(),
                            &root,
                            &p,
                            self.settings.language,
                            now_ms,
                        )
                    })?,
                )
            }
            "macros.delete" => {
                let p: crate::protocol::MacrosDeleteParams =
                    parse_params::<rpc_method::MacrosDelete>(method, params)?;
                let root = self
                    .open
                    .as_ref()
                    .map(|o| o.vault.root_path().to_owned())
                    .ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::MacrosDelete>(
                    method,
                    with_newest(|| {
                        crate::extensions_m9b::macros_delete(
                            self.fs.as_ref(),
                            &root,
                            &p,
                            self.settings.language,
                        )
                    })?,
                )
            }
            "macros.expand" => {
                let p: crate::protocol::MacrosExpandParams =
                    parse_params::<rpc_method::MacrosExpand>(method, params)?;
                reply::<rpc_method::MacrosExpand>(method, self.macros_expand_with_runtime(&p))
            }
            "extensions.approvalReview" => {
                let p: crate::protocol::ExtensionApprovalReviewParams =
                    parse_params::<rpc_method::ExtensionsApprovalReview>(method, params)?;
                let root = self.open.as_ref().map(|o| o.vault.root_path().to_owned());
                let index = self.open.as_ref().map(|o| &o.index);
                reply::<rpc_method::ExtensionsApprovalReview>(
                    method,
                    crate::extensions_m9b::extensions_approval_review(
                        self.fs.as_ref(),
                        root.as_deref(),
                        index,
                        &p,
                        self.settings.language,
                    )?,
                )
            }
            "extensions.approveVersion" => {
                let p: crate::protocol::ExtensionApproveVersionParams =
                    parse_params::<rpc_method::ExtensionsApproveVersion>(method, params)?;
                let res = self.extensions_approve_version_impl(&p)?;
                reply::<rpc_method::ExtensionsApproveVersion>(method, res)
            }
            "extensions.getSettings" => {
                let p: crate::protocol::ExtensionSettingsParams =
                    parse_params::<rpc_method::ExtensionsGetSettings>(method, params)?;
                let vault = self.open.as_mut().map(|o| &mut o.vault);
                let res = crate::extensions_m9b::extensions_get_settings(
                    &mut self.ext_runtime,
                    vault,
                    &p,
                    self.settings.language,
                )?;
                reply::<rpc_method::ExtensionsGetSettings>(method, res)
            }
            "extensions.setSetting" => {
                let p: crate::protocol::ExtensionSetSettingParams =
                    parse_params::<rpc_method::ExtensionsSetSetting>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let before = open
                    .vault
                    .store_ref()
                    .key_snapshot(&crate::extensions_m9b::settings_key_of(&p.extension_id));
                let res = crate::extensions_m9b::extensions_set_setting(
                    &mut self.ext_runtime,
                    &mut open.vault,
                    &p,
                    self.settings.language,
                )?;
                // Saved now, so a plugin host opened next (a command, a view) reads them; a
                // failure is this request's answer, and the setting it refused is not saved later.
                if let Err(error) = self.persist_device_store(SaveTrigger::Answer) {
                    if let Some(open) = self.open.as_mut() {
                        open.vault.store().restore_key(before);
                    }
                    return Err(crate::extensions_m9b::settings_save_error(
                        &res.title,
                        &error,
                        self.settings.language,
                    ));
                }
                // Views and commands read the setting anew (`brulion.setting`).
                let rev = self.ext_runtime.bump_revision();
                self.emit(ShellEvent::ExtensionsChanged { revision: rev });
                reply::<rpc_method::ExtensionsSetSetting>(method, res)
            }
            "extensions.resetSettings" => {
                let p: crate::protocol::ExtensionSettingsParams =
                    parse_params::<rpc_method::ExtensionsResetSettings>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let before = open
                    .vault
                    .store_ref()
                    .key_snapshot(&crate::extensions_m9b::settings_key_of(&p.extension_id));
                let res = crate::extensions_m9b::extensions_reset_settings(
                    &mut self.ext_runtime,
                    &mut open.vault,
                    &p,
                    self.settings.language,
                )?;
                // Saved now, so a plugin host opened next (a command, a view) reads them; a
                // failure is this request's answer, and the setting it refused is not saved later.
                if let Err(error) = self.persist_device_store(SaveTrigger::Answer) {
                    if let Some(open) = self.open.as_mut() {
                        open.vault.store().restore_key(before);
                    }
                    return Err(crate::extensions_m9b::settings_save_error(
                        &res.title,
                        &error,
                        self.settings.language,
                    ));
                }
                let rev = self.ext_runtime.bump_revision();
                self.emit(ShellEvent::ExtensionsChanged { revision: rev });
                reply::<rpc_method::ExtensionsResetSettings>(method, res)
            }
            "extensions.contributions" => {
                let p: crate::protocol::ExtensionContributionsParams =
                    parse_params::<rpc_method::ExtensionsContributions>(method, params)?;
                let res = self.extension_contributions(&p);
                reply::<rpc_method::ExtensionsContributions>(method, res)
            }
            "extensions.activateContribution" => {
                let p: crate::protocol::ExtensionActivateContributionParams =
                    parse_params::<rpc_method::ExtensionsActivateContribution>(method, params)?;
                let res = self.extensions_activate_contribution_impl(&p)?;
                reply::<rpc_method::ExtensionsActivateContribution>(method, res)
            }
            "extensions.answerQuestion" => {
                let p: crate::protocol::ExtensionAnswerQuestionParams =
                    parse_params::<rpc_method::ExtensionsAnswerQuestion>(method, params)?;
                let res = self.answer_waiting_command(&p)?;
                reply::<rpc_method::ExtensionsAnswerQuestion>(method, res)
            }
            "extensions.sandboxRenderView" => {
                let p: crate::protocol::ExtensionSandboxRenderViewParams =
                    parse_params::<rpc_method::ExtensionsSandboxRenderView>(method, params)?;
                let res = self.extensions_render_view_impl(&p);
                reply::<rpc_method::ExtensionsSandboxRenderView>(method, res)
            }
            "extensions.sandboxEvalConsole" => {
                let p: crate::protocol::ExtensionSandboxEvalConsoleParams =
                    parse_params::<rpc_method::ExtensionsSandboxEvalConsole>(method, params)?;
                let vault = self.open.as_ref().map(|o| &o.vault);
                let index = self.open.as_ref().map(|o| &o.index);
                let date = self.clock.now_local().date();
                reply::<rpc_method::ExtensionsSandboxEvalConsole>(
                    method,
                    crate::extensions_m9b::extensions_sandbox_eval_console(
                        self.fs.as_ref(),
                        vault,
                        index,
                        &self.extension_enabled,
                        &p,
                        self.settings.language,
                        date,
                    ),
                )
            }
            "runtime.inspect" => {
                let _p: crate::protocol::NoParams =
                    parse_params::<rpc_method::RuntimeInspect>(method, params)?;
                let res = self.runtime_inspect_impl();
                reply::<rpc_method::RuntimeInspect>(method, res)
            }
            "plugin.docs.list" => {
                let _p: crate::protocol::NoParams =
                    parse_params::<rpc_method::PluginDocsList>(method, params)?;
                let res = self.plugin_docs_list_impl();
                reply::<rpc_method::PluginDocsList>(method, res)
            }
            "plugin.docs.read" => {
                let p: crate::protocol::PluginDocsReadParams =
                    parse_params::<rpc_method::PluginDocsRead>(method, params)?;
                let res = self.plugin_docs_read_impl(&p)?;
                reply::<rpc_method::PluginDocsRead>(method, res)
            }
            "plugins.profile.get" => {
                let p: crate::protocol::PluginsProfileScopeParams =
                    parse_optional_params::<rpc_method::PluginsProfileGet>(method, params)?;
                let res = self.plugins_profile_get_impl(&p);
                reply::<rpc_method::PluginsProfileGet>(method, res)
            }
            "plugins.profile.setDeviceOverride" => {
                let p: crate::protocol::PluginsProfileDevicePatchParams =
                    parse_optional_params::<rpc_method::PluginsProfileSetDeviceOverride>(
                        method, params,
                    )?;
                let res = self.plugins_profile_set_device_override_impl(&p)?;
                reply::<rpc_method::PluginsProfileSetDeviceOverride>(method, res)
            }
            "plugins.toolsets.set" => {
                let p: crate::protocol::PluginsToolsetsSetParams =
                    parse_params::<rpc_method::PluginsToolsetsSet>(method, params)?;
                let res = self.plugins_toolsets_set_impl(&p)?;
                reply::<rpc_method::PluginsToolsetsSet>(method, res)
            }
            "agents.presets.list" => {
                let _p: crate::protocol::NoParams =
                    parse_params::<rpc_method::AgentsPresetsList>(method, params)?;
                let res = self.agents_presets_list_impl();
                reply::<rpc_method::AgentsPresetsList>(method, res)
            }
            "agents.presets.save" => {
                let p: crate::protocol::AgentsPresetSaveParams =
                    parse_params::<rpc_method::AgentsPresetsSave>(method, params)?;
                let res = self.agents_presets_save_impl(&p)?;
                reply::<rpc_method::AgentsPresetsSave>(method, res)
            }
            "agents.presets.delete" => {
                let p: crate::protocol::AgentsPresetDeleteParams =
                    parse_params::<rpc_method::AgentsPresetsDelete>(method, params)?;
                let res = self.agents_presets_delete_impl(&p)?;
                reply::<rpc_method::AgentsPresetsDelete>(method, res)
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }

    /// Snapshot of device-local plugin profile overrides (for `shell-state.json` or WASM snapshots).
    pub fn device_plugin_profile_snapshot(
        &self,
    ) -> crate::plugin_profiles::DevicePluginProfileState {
        self.device_plugin_profile.clone()
    }

    /// Restores device-local plugin profile overrides (never synced in vault files).
    pub fn restore_device_plugin_profile(
        &mut self,
        mut state: crate::plugin_profiles::DevicePluginProfileState,
    ) {
        state.normalize();
        self.device_plugin_profile = state;
    }

    /// Replaces ephemeral Layer 4 session overrides (CLI `--preset`/`--toolset`, live overrides).
    pub fn set_session_plugin_profile(
        &mut self,
        state: crate::plugin_profiles::SessionPluginProfileState,
    ) {
        self.session_plugin_profile = state;
    }

    /// Sets Restricted Mode state on the shell (suppresses non-built-in plugin toolsets and seams).
    pub fn set_restricted_mode(&mut self, restricted: bool) {
        self.restricted_mode = restricted;
    }

    /// Returns whether Restricted Mode is currently active on the shell.
    pub fn is_restricted_mode(&self) -> bool {
        self.restricted_mode
    }

    pub(super) fn read_notebook_plugin_profile(
        &mut self,
    ) -> crate::plugin_profiles::ParsedNotebookProfile {
        use crate::plugin_profiles::{
            extract_plugins_block, merge_notebook_profiles, parse_notebook_profile_toml,
        };
        use brulion_vault::config::VAULT_PROFILE_PATH;

        let Some(open) = self.open.as_mut() else {
            return crate::plugin_profiles::ParsedNotebookProfile::default();
        };
        let file_profile = open
            .vault
            .read_text(VAULT_PROFILE_PATH)
            .map(|raw| parse_notebook_profile_toml(&raw, VAULT_PROFILE_PATH));

        let note_text = open.vault.settings_note_text().to_owned();
        let block = extract_plugins_block(&note_text);
        let note_profile = (!block.trim().is_empty()).then(|| {
            let raw_label = open.vault.settings_note();
            let label = if raw_label.is_empty() {
                "Notebook settings.md"
            } else {
                raw_label
            };
            parse_notebook_profile_toml(&block, &format!("{label} ```brulion-plugins"))
        });

        merge_notebook_profiles(file_profile, note_profile)
    }

    fn persist_device_plugin_profile_to_store(&mut self) {
        if let Some(open) = self.open.as_mut()
            && let Ok(raw) = serde_json::to_string(&self.device_plugin_profile)
        {
            open.vault.store().set(
                crate::plugin_profiles::DEVICE_STORE_PLUGIN_PROFILE_KEY,
                brulion_qtjson::Value::from(raw),
            );
        }
        self.bump_state_revision();
    }

    fn manifest_toolsets_to_dto(
        toolsets: &[brulion_wasm_plugins::ManifestToolset],
    ) -> Vec<crate::protocol::PluginManifestToolsetDto> {
        toolsets
            .iter()
            .map(|ts| crate::protocol::PluginManifestToolsetDto {
                id: ts.id.clone(),
                label: ts.label.clone(),
                default_enabled: ts.default_enabled,
                tools: ts
                    .tools
                    .iter()
                    .map(|t| crate::protocol::PluginManifestToolDto {
                        name: t.name.clone(),
                        description: t.description.clone(),
                        input_schema: t.input_schema.clone(),
                        mutates: t.mutates,
                    })
                    .collect(),
            })
            .collect()
    }

    fn manifest_seams_to_dto(
        seams: &[brulion_wasm_plugins::ManifestSeam],
    ) -> Vec<crate::protocol::PluginManifestSeamDto> {
        seams
            .iter()
            .map(|s| crate::protocol::PluginManifestSeamDto {
                seam: s.seam.clone(),
                key: s.key.clone(),
                label: s.label.clone(),
            })
            .collect()
    }

    pub(super) fn discover_plugin_records(
        &mut self,
    ) -> Vec<crate::plugin_profiles::DiscoveredPluginRecord> {
        use crate::plugin_profiles::DiscoveredPluginRecord;

        let mut by_id: BTreeMap<String, DiscoveredPluginRecord> = BTreeMap::new();
        let lang = self.settings.language;
        let list = self.extensions_list_result();

        for ext in list.extensions {
            let mut rec = DiscoveredPluginRecord {
                id: ext.id.clone(),
                name: ext.name.clone(),
                built_in: ext.built_in,
                approved: ext.built_in || ext.trusted,
                ephemeral: false,
                default_enabled: ext.built_in,
                generation: u64::from(ext.enabled),
                toolsets: Vec::new(),
                seams: Vec::new(),
                middleware: Vec::new(),
                middleware_priority: 0,
            };

            if ext.built_in {
                if let Some(summary) = self.ext_runtime.inspect_builtin_wasm(&ext.id, lang) {
                    rec.toolsets = Self::manifest_toolsets_to_dto(&summary.toolsets);
                    rec.seams = Self::manifest_seams_to_dto(&summary.seams);
                    rec.middleware = summary.middleware;
                    rec.middleware_priority = summary.middleware_priority;
                }
            } else if let Some(rel_path) = ext.id.strip_prefix("wasm:")
                && let Some(open) = self.open.as_ref()
            {
                let root = open.vault.root_path().to_string();
                let approval =
                    verify_extension_approval(self.fs.as_ref(), &root, rel_path, Some(&open.index));
                if let ExtensionApproval::Approved(approved) = approval {
                    rec.approved = true;
                    if let Ok((wp, bytes, hash)) = approved.into_verified_wasm()
                        && let Ok(summary) = self.ext_runtime.inspect_wasm_cached(
                            &ext.id,
                            &wp.title,
                            &hash,
                            &wp.permissions,
                            &bytes,
                            lang,
                        )
                    {
                        rec.toolsets = Self::manifest_toolsets_to_dto(&summary.toolsets);
                        rec.seams = Self::manifest_seams_to_dto(&summary.seams);
                        rec.middleware = summary.middleware;
                        rec.middleware_priority = summary.middleware_priority;
                    }
                } else {
                    rec.approved = false;
                }
            }
            by_id.insert(rec.id.clone(), rec);
        }

        if let Some(overlay) = self.ext_runtime.host_overlay().cloned() {
            for live in overlay.runtime_plugins {
                let is_builtin = crate::ext_registry::is_builtin_extension_id(&live.id);
                let approved =
                    is_builtin || live.ephemeral || by_id.get(&live.id).is_some_and(|r| r.approved);
                by_id.insert(
                    live.id.clone(),
                    DiscoveredPluginRecord {
                        id: live.id,
                        name: live.name,
                        built_in: is_builtin,
                        approved,
                        ephemeral: live.ephemeral,
                        default_enabled: true,
                        generation: live.generation,
                        toolsets: live.toolsets,
                        seams: live.seams,
                        middleware: live.middleware,
                        middleware_priority: live.middleware_priority,
                    },
                );
            }
        }

        by_id.into_values().collect()
    }

    pub(super) fn plugins_profile_get_impl(
        &mut self,
        params: &crate::protocol::PluginsProfileScopeParams,
    ) -> crate::protocol::ResolvedPluginProfileDto {
        use crate::plugin_profiles::{ProfileResolveContext, resolve_plugin_profile};

        let discovered = self.discover_plugin_records();
        let notebook = self.read_notebook_plugin_profile();

        let thread = params
            .thread_id
            .as_deref()
            .and_then(|id| self.agent_threads.iter().find(|t| t.id == id))
            .cloned();

        let project_id = params
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                thread
                    .as_ref()
                    .map(|t| t.project.clone())
                    .filter(|s| !s.is_empty())
            });

        let notes_access = params
            .notes_access
            .unwrap_or_else(|| thread.as_ref().and_then(|t| t.notes_access).unwrap_or(true));
        let restricted_mode = params.restricted_mode.unwrap_or(self.restricted_mode);

        let ctx = ProfileResolveContext {
            project_id,
            thread_preset_id: thread.as_ref().and_then(|t| t.preset_id.clone()),
            explicit_preset_id: params
                .preset_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            thread_switched_tools: thread
                .as_ref()
                .map(|t| t.switched_tools.clone())
                .unwrap_or_default(),
            notes_access,
            read_only: params.read_only.unwrap_or(false),
            restricted_mode,
        };

        // Snapshot effective extension switches scoped to the open vault.
        let vault_root = self.open.as_ref().map(|o| o.vault.root_path());
        let mut ext_enabled = BTreeMap::new();
        for rec in &discovered {
            let scoped_key = vault_root.map(|r| format!("{r}::{}", rec.id));
            if let Some(k) = scoped_key.as_deref()
                && let Some(&v) = self.extension_enabled.get(k)
            {
                ext_enabled.insert(rec.id.clone(), v);
            } else if let Some(&v) = self.extension_enabled.get(&rec.id) {
                ext_enabled.insert(rec.id.clone(), v);
            }
        }

        resolve_plugin_profile(
            &discovered,
            &notebook,
            &self.device_plugin_profile,
            &ext_enabled,
            &self.session_plugin_profile,
            &ctx,
        )
    }

    fn plugins_profile_set_device_override_impl(
        &mut self,
        params: &crate::protocol::PluginsProfileDevicePatchParams,
    ) -> Result<crate::protocol::ResolvedPluginProfileDto, RpcError> {
        if let Some(plugins) = &params.plugins {
            for (k, val) in plugins {
                let id = k.trim();
                if id.is_empty() {
                    continue;
                }
                match val {
                    Some(b) => {
                        self.device_plugin_profile
                            .plugins
                            .insert(id.to_string(), *b);
                    }
                    None => {
                        self.device_plugin_profile.plugins.remove(id);
                    }
                }
            }
        }
        if let Some(toolsets) = &params.toolsets {
            for (k, val) in toolsets {
                let key = k.trim();
                if crate::plugin_profiles::parse_toolset_key(key).is_none() {
                    return Err(RpcError::invalid_params(format!(
                        "Invalid toolset key `{key}` (expected `<plugin_id>:<toolset_id>`)"
                    )));
                }
                match val {
                    Some(b) => {
                        self.device_plugin_profile
                            .toolsets
                            .insert(key.to_string(), *b);
                    }
                    None => {
                        self.device_plugin_profile.toolsets.remove(key);
                    }
                }
            }
        }
        if let Some(proj_toolsets) = &params.project_toolsets {
            let proj_id = params
                .project_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    RpcError::invalid_params("projectId is required when setting projectToolsets")
                })?;
            let entry = self
                .device_plugin_profile
                .project_toolsets
                .entry(proj_id.to_string())
                .or_default();
            for (k, val) in proj_toolsets {
                let key = k.trim();
                if crate::plugin_profiles::parse_toolset_key(key).is_none() {
                    return Err(RpcError::invalid_params(format!(
                        "Invalid toolset key `{key}` (expected `<plugin_id>:<toolset_id>`)"
                    )));
                }
                match val {
                    Some(b) => {
                        entry.insert(key.to_string(), *b);
                    }
                    None => {
                        entry.remove(key);
                    }
                }
            }
        }
        self.device_plugin_profile.normalize();
        self.persist_device_plugin_profile_to_store();
        let rev = self.ext_runtime.bump_revision();
        self.emit(ShellEvent::ExtensionsChanged { revision: rev });
        let scope = params.scope.clone().unwrap_or_default();
        Ok(self.plugins_profile_get_impl(&scope))
    }

    fn plugins_toolsets_set_impl(
        &mut self,
        params: &crate::protocol::PluginsToolsetsSetParams,
    ) -> Result<crate::protocol::PluginsToolsetsSetResult, RpcError> {
        use crate::plugin_profiles::{
            parse_notebook_profile_toml, parse_toolset_key, serialize_notebook_profile_toml,
        };
        use brulion_vault::config::VAULT_PROFILE_PATH;

        let key = params.toolset_key.trim();
        if parse_toolset_key(key).is_none() {
            return Err(RpcError::invalid_params(format!(
                "Invalid toolsetKey `{key}` (expected `<plugin_id>:<toolset_id>`)"
            )));
        }

        let mut resolve_scope = crate::protocol::PluginsProfileScopeParams::default();
        match params.scope.trim() {
            "global" => {
                match params.enabled {
                    Some(b) => {
                        self.device_plugin_profile
                            .toolsets
                            .insert(key.to_string(), b);
                    }
                    None => {
                        self.device_plugin_profile.toolsets.remove(key);
                    }
                }
                self.device_plugin_profile.normalize();
                self.persist_device_plugin_profile_to_store();
            }
            "project" => {
                let project_id = params
                    .scope_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        RpcError::invalid_params(
                            "scopeId (projectId) is required for project scope",
                        )
                    })?;
                let map = self
                    .device_plugin_profile
                    .project_toolsets
                    .entry(project_id.to_string())
                    .or_default();
                match params.enabled {
                    Some(b) => {
                        map.insert(key.to_string(), b);
                    }
                    None => {
                        map.remove(key);
                    }
                }
                self.device_plugin_profile.normalize();
                self.persist_device_plugin_profile_to_store();
                resolve_scope.project_id = Some(project_id.to_string());
            }
            "notebook" => {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let mut data = open
                    .vault
                    .read_text(VAULT_PROFILE_PATH)
                    .map(|raw| parse_notebook_profile_toml(&raw, VAULT_PROFILE_PATH).data)
                    .unwrap_or_default();
                match params.enabled {
                    Some(b) => {
                        data.toolsets.insert(key.to_string(), b);
                    }
                    None => {
                        data.toolsets.remove(key);
                    }
                }
                let serialized = serialize_notebook_profile_toml(&data);
                if !open
                    .vault
                    .write_text(VAULT_PROFILE_PATH, &serialized, ChangeSource::User)
                {
                    return Err(RpcError::io(format!(
                        "Failed to write {VAULT_PROFILE_PATH}"
                    )));
                }
                let vault_path = open.vault.root_path().to_string();
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
            }
            "thread" => {
                let thread_id = params
                    .scope_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        RpcError::invalid_params("scopeId (threadId) is required for thread scope")
                    })?;
                let Some(idx) = self.agent_threads.iter().position(|t| t.id == thread_id) else {
                    return Err(RpcError::not_found(format!(
                        "Agent thread not found: {thread_id}"
                    )));
                };
                match params.enabled {
                    Some(b) => {
                        self.agent_threads[idx]
                            .switched_tools
                            .insert(key.to_string(), b);
                    }
                    None => {
                        self.agent_threads[idx].switched_tools.remove(key);
                    }
                }
                self.agent_threads[idx].updated_at_ms = self.clock.now_utc_ms();
                let snapshot = self.agent_threads[idx].clone();
                let _ = self.persist_agent_thread(&snapshot);
                resolve_scope.thread_id = Some(thread_id.to_string());
            }
            other => {
                return Err(RpcError::invalid_params(format!(
                    "Invalid scope `{other}` (expected global, notebook, project, or thread)"
                )));
            }
        }

        let rev = self.ext_runtime.bump_revision();
        self.emit(ShellEvent::ExtensionsChanged { revision: rev });
        Ok(crate::protocol::PluginsToolsetsSetResult {
            profile: self.plugins_profile_get_impl(&resolve_scope),
        })
    }

    fn agents_presets_list_impl(&mut self) -> crate::protocol::AgentsPresetsListResult {
        let resolved =
            self.plugins_profile_get_impl(&crate::protocol::PluginsProfileScopeParams::default());
        crate::protocol::AgentsPresetsListResult {
            presets: resolved.presets,
            warnings: resolved.warnings,
        }
    }

    fn agents_presets_save_impl(
        &mut self,
        params: &crate::protocol::AgentsPresetSaveParams,
    ) -> Result<crate::protocol::AgentsPresetsListResult, RpcError> {
        use crate::plugin_profiles::{
            is_valid_preset_id, parse_notebook_profile_toml, parse_toolset_key,
            serialize_notebook_profile_toml,
        };
        use brulion_vault::config::VAULT_PROFILE_PATH;

        let mut preset = params.preset.clone();
        preset.id = preset.id.trim().to_string();
        if !is_valid_preset_id(&preset.id) {
            return Err(RpcError::invalid_params(format!(
                "Invalid preset id `{}` (expected [a-z0-9][a-z0-9._-]{{0,63}})",
                preset.id
            )));
        }
        if preset.label.trim().is_empty() {
            preset.label = preset.id.clone();
        }
        for key in preset.toolsets.keys() {
            if parse_toolset_key(key).is_none() {
                return Err(RpcError::invalid_params(format!(
                    "Invalid toolset key `{key}` in preset `{}`",
                    preset.id
                )));
            }
        }

        match params.scope.trim() {
            "device" => {
                preset.source = "device".to_string();
                if let Some(existing) = self
                    .device_plugin_profile
                    .presets
                    .iter_mut()
                    .find(|p| p.id == preset.id)
                {
                    *existing = preset;
                } else {
                    if self.device_plugin_profile.presets.len() >= brulion_wasm_plugins::MAX_PRESETS
                    {
                        return Err(RpcError::invalid_params(format!(
                            "Maximum {} device presets reached",
                            brulion_wasm_plugins::MAX_PRESETS
                        )));
                    }
                    self.device_plugin_profile.presets.push(preset);
                }
                self.device_plugin_profile.normalize();
                self.persist_device_plugin_profile_to_store();
            }
            "notebook" => {
                preset.source = "notebook".to_string();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let mut data = open
                    .vault
                    .read_text(VAULT_PROFILE_PATH)
                    .map(|raw| parse_notebook_profile_toml(&raw, VAULT_PROFILE_PATH).data)
                    .unwrap_or_default();
                if !data.presets.contains_key(&preset.id)
                    && data.presets.len() >= brulion_wasm_plugins::MAX_PRESETS
                {
                    return Err(RpcError::invalid_params(format!(
                        "Maximum {} notebook presets reached",
                        brulion_wasm_plugins::MAX_PRESETS
                    )));
                }
                data.presets.insert(preset.id.clone(), preset);
                let serialized = serialize_notebook_profile_toml(&data);
                if !open
                    .vault
                    .write_text(VAULT_PROFILE_PATH, &serialized, ChangeSource::User)
                {
                    return Err(RpcError::io(format!(
                        "Failed to write {VAULT_PROFILE_PATH}"
                    )));
                }
                let vault_path = open.vault.root_path().to_string();
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
            }
            other => {
                return Err(RpcError::invalid_params(format!(
                    "Invalid preset scope `{other}` (expected device or notebook)"
                )));
            }
        }

        Ok(self.agents_presets_list_impl())
    }

    fn agents_presets_delete_impl(
        &mut self,
        params: &crate::protocol::AgentsPresetDeleteParams,
    ) -> Result<crate::protocol::AgentsPresetsListResult, RpcError> {
        use crate::plugin_profiles::{
            parse_notebook_profile_toml, serialize_notebook_profile_toml,
        };
        use brulion_vault::config::VAULT_PROFILE_PATH;

        let id = params.id.trim();
        if id.is_empty() {
            return Err(RpcError::invalid_params("Preset id is required"));
        }
        match params.scope.trim() {
            "device" => {
                self.device_plugin_profile.presets.retain(|p| p.id != id);
                self.persist_device_plugin_profile_to_store();
            }
            "notebook" => {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let mut data = open
                    .vault
                    .read_text(VAULT_PROFILE_PATH)
                    .map(|raw| parse_notebook_profile_toml(&raw, VAULT_PROFILE_PATH).data)
                    .unwrap_or_default();
                data.presets.remove(id);
                let serialized = serialize_notebook_profile_toml(&data);
                if !open
                    .vault
                    .write_text(VAULT_PROFILE_PATH, &serialized, ChangeSource::User)
                {
                    return Err(RpcError::io(format!(
                        "Failed to write {VAULT_PROFILE_PATH}"
                    )));
                }
                let vault_path = open.vault.root_path().to_string();
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
            }
            other => {
                return Err(RpcError::invalid_params(format!(
                    "Invalid preset scope `{other}` (expected device or notebook)"
                )));
            }
        }
        Ok(self.agents_presets_list_impl())
    }

    fn runtime_inspect_impl(&mut self) -> crate::protocol::RuntimeInspectResult {
        use std::collections::BTreeMap;

        use crate::protocol::{PluginEffectDto, RuntimeInspectResult, RuntimePluginInspectDto};

        let mut by_id: BTreeMap<String, RuntimePluginInspectDto> = BTreeMap::new();
        let discovered = self.discover_plugin_records();
        let discovered_by_id: BTreeMap<String, crate::plugin_profiles::DiscoveredPluginRecord> =
            discovered.into_iter().map(|r| (r.id.clone(), r)).collect();

        // First populate from built-in and discovered enabled plugins (no untrusted execution).
        let list = self.extensions_list_result();
        for ext in list.extensions {
            let mut effects = Vec::new();
            for cmd in &ext.commands {
                effects.push(PluginEffectDto {
                    plugin_id: ext.id.clone(),
                    generation: u64::from(ext.enabled),
                    kind: "command".to_string(),
                    key: cmd.id.clone(),
                });
            }
            if let Some(views) = &ext.views {
                for view in views {
                    effects.push(PluginEffectDto {
                        plugin_id: ext.id.clone(),
                        generation: u64::from(ext.enabled),
                        kind: "view".to_string(),
                        key: view.id.clone(),
                    });
                }
            }
            for hook in &ext.reactions {
                effects.push(PluginEffectDto {
                    plugin_id: ext.id.clone(),
                    generation: u64::from(ext.enabled),
                    kind: "hook".to_string(),
                    key: hook.clone(),
                });
            }
            let disc = discovered_by_id.get(&ext.id);
            let toolsets = disc.map(|d| d.toolsets.clone()).unwrap_or_default();
            let seams = disc.map(|d| d.seams.clone()).unwrap_or_default();
            let middleware = disc.map(|d| d.middleware.clone()).unwrap_or_default();
            let middleware_priority = disc.map(|d| d.middleware_priority).unwrap_or(0);
            let toolset_ids = toolsets.iter().map(|t| t.id.clone()).collect();
            let seam_keys = seams
                .iter()
                .map(|s| format!("{}:{}", s.seam, s.key))
                .collect();

            by_id.insert(
                ext.id.clone(),
                RuntimePluginInspectDto {
                    id: ext.id,
                    name: ext.name,
                    version: String::new(),
                    generation: u64::from(ext.enabled),
                    abi_version: brulion_wasm_plugins::ABI_VERSION_V1,
                    ephemeral: false,
                    source_lang: if ext.built_in {
                        "rust".to_string()
                    } else {
                        "wasm".to_string()
                    },
                    declared_caps: Vec::new(),
                    permissions: Vec::new(),
                    requires: Vec::new(),
                    missing_requires: Vec::new(),
                    status: if ext.enabled {
                        "active".to_string()
                    } else {
                        "disabled".to_string()
                    },
                    error: None,
                    effects,
                    docs_topics: Vec::new(),
                    toolset_ids,
                    toolsets,
                    seam_keys,
                    seams,
                    middleware,
                    middleware_priority,
                },
            );
        }

        // Overlay live/ephemeral plugin kernel snapshots pushed by the desktop/Android VM.
        if let Some(overlay) = self.ext_runtime.host_overlay() {
            for live in &overlay.runtime_plugins {
                by_id.insert(live.id.clone(), live.clone());
            }
        }

        let profile =
            self.plugins_profile_get_impl(&crate::protocol::PluginsProfileScopeParams::default());

        RuntimeInspectResult {
            runtime: WasmEngine::version(),
            abi_supported: vec![
                brulion_wasm_plugins::ABI_VERSION_V1,
                brulion_wasm_plugins::ABI_VERSION_V2,
            ],
            plugins: by_id.into_values().collect(),
            seams: profile.seams,
            middleware_chains: profile.middleware,
            active_preset_id: profile.active_preset_id,
            profile_warnings: profile.warnings,
        }
    }

    fn plugin_docs_list_impl(&mut self) -> crate::protocol::PluginDocsListResult {
        use std::collections::BTreeMap;

        use crate::protocol::{PluginDocSummaryDto, PluginDocsListResult};

        let mut by_id: BTreeMap<String, PluginDocSummaryDto> = BTreeMap::new();
        let list = self.extensions_list_result();
        for ext in list.extensions {
            by_id.insert(
                ext.id.clone(),
                PluginDocSummaryDto {
                    id: ext.id,
                    name: ext.name,
                    description: ext.description,
                    has_readme: true,
                    topics: Vec::new(),
                },
            );
        }
        if let Some(overlay) = self.ext_runtime.host_overlay() {
            for live in &overlay.runtime_plugins {
                by_id
                    .entry(live.id.clone())
                    .and_modify(|e| {
                        if !live.docs_topics.is_empty() {
                            e.topics = live.docs_topics.clone();
                        }
                    })
                    .or_insert_with(|| PluginDocSummaryDto {
                        id: live.id.clone(),
                        name: live.name.clone(),
                        description: String::new(),
                        has_readme: true,
                        topics: live.docs_topics.clone(),
                    });
            }
        }
        PluginDocsListResult {
            plugins: by_id.into_values().collect(),
        }
    }

    fn plugin_docs_read_impl(
        &mut self,
        params: &crate::protocol::PluginDocsReadParams,
    ) -> Result<crate::protocol::PluginDocsReadResult, RpcError> {
        use crate::protocol::{PluginDocHeadingDto, PluginDocsReadResult};

        let id = params.id.trim();
        if id.is_empty() {
            return Err(RpcError::invalid_params(
                "plugin.docs.read requires non-empty `id`",
            ));
        }
        let topic = params
            .topic
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("README");
        if topic.contains("..") || topic.contains('/') || topic.contains('\\') {
            return Err(RpcError::invalid_params(format!(
                "invalid doc topic `{topic}`"
            )));
        }

        let list = self.extensions_list_result();
        let wanted = canonical_extension_id(id);
        let summary = list
            .extensions
            .iter()
            .find(|e| e.id == id || e.id == wanted)
            .cloned();

        let markdown = if let Some(ext) = summary {
            if !topic.eq_ignore_ascii_case("README") {
                return Err(RpcError::not_found(format!(
                    "Plugin `{id}` has no doc topic `{topic}`"
                )));
            }
            let mut doc = format!("# {}\n\n{}\n", ext.name, ext.description);
            if !ext.commands.is_empty() {
                doc.push_str("\n## Commands\n\n");
                for c in &ext.commands {
                    doc.push_str(&format!("- `{}` — {}\n", c.id, c.title));
                }
            }
            if let Some(views) = &ext.views
                && !views.is_empty()
            {
                doc.push_str("\n## Views\n\n");
                for v in views {
                    doc.push_str(&format!("- `{}` — {}\n", v.id, v.title));
                }
            }
            (ext.id, ext.name, doc)
        } else if let Some(live) = self
            .ext_runtime
            .host_overlay()
            .and_then(|o| {
                o.runtime_plugins
                    .iter()
                    .find(|p| p.id == id || p.id == wanted)
            })
            .cloned()
        {
            if !topic.eq_ignore_ascii_case("README") {
                return Err(RpcError::not_found(format!(
                    "Plugin `{id}` doc topic `{topic}` is not available via shell cache"
                )));
            }
            let mut doc = format!("# {}\n\n", live.name);
            if !live.effects.is_empty() {
                doc.push_str("## Effects\n\n");
                for eff in &live.effects {
                    doc.push_str(&format!("- `{}`: `{}`\n", eff.kind, eff.key));
                }
            }
            (live.id, live.name, doc)
        } else {
            return Err(RpcError::not_found(format!("Plugin not found: {id}")));
        };

        let outline_raw = brulion_wasm_plugins::extract_markdown_outline(&markdown.2);
        let content = if params.outline {
            String::new()
        } else if let Some(sec) = params
            .section
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            brulion_wasm_plugins::extract_markdown_section(&markdown.2, sec).ok_or_else(|| {
                RpcError::not_found(format!("Section `{sec}` not found in `{id}:{topic}`"))
            })?
        } else {
            markdown.2
        };

        Ok(PluginDocsReadResult {
            id: markdown.0,
            topic: topic.to_string(),
            title: markdown.1,
            content,
            outline: outline_raw
                .into_iter()
                .map(|h| PluginDocHeadingDto {
                    level: h.level,
                    title: h.title,
                    line: h.line,
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use brulion_host::testing::FixedClock;
    use brulion_vault::MemFs;
    use jiff::civil::date;
    use serde_json::json;

    use super::*;

    /// A command of an item in a block's menu gets that block (`ctx.block`): the Gym's `tidy`
    /// rewrites the line the menu was opened on, read with the line the editor's blocks carry;
    /// the same command from the palette (no block) changes nothing.
    #[test]
    fn a_block_items_command_gets_the_block_it_was_used_on() {
        let fs = MemFs::new();
        fs.mkdir_p("/v");
        let before = "# Linie\n\n- [[Przysiad]] 100kg 3x5\n- dalej\n";
        fs.write_file("/v/Linie.md", before.as_bytes(), None);
        let mut shell = AppShell::new(
            Arc::new(fs.clone()),
            Arc::new(FixedClock::new(
                date(2026, 12, 22).at(9, 0, 0, 0),
                1_797_930_000_000,
            )),
            ShellConfig {
                vault_path: Some("/v".to_owned()),
                time_zone: TimeZone::UTC,
                ..ShellConfig::default()
            },
        );
        let page: crate::protocol::PageDetail = serde_json::from_value(
            shell
                .handle_rpc("page.read", json!({ "pageId": "Linie.md" }))
                .expect("page.read"),
        )
        .expect("a page");
        let line = page
            .blocks
            .iter()
            .find(|b| b.text.contains("Przysiad"))
            .and_then(|b| b.line)
            .expect("the block's line");
        let text =
            |fs: &MemFs| String::from_utf8(fs.file("/v/Linie.md").expect("the note")).unwrap();

        // From the palette there is no block: the Gym says to put the caret on a set.
        let palette = shell
            .handle_rpc(
                "extensions.runCommand",
                json!({ "extensionId": "silownia", "commandId": "tidy", "page": "Linie" }),
            )
            .expect("extensions.runCommand");
        assert_eq!(palette["ok"], true, "{palette}");
        assert_eq!(text(&fs), before);

        let context = crate::ext_command::CommandContext::for_item(
            "blockMenu",
            &crate::protocol::ExtensionActivateContributionParams {
                extension: "silownia".into(),
                id: "tidy".into(),
                slot: "blockMenu".into(),
                page_path: Some("Linie.md".into()),
                line: Some(i32::try_from(line).expect("a small line")),
                ..Default::default()
            },
        );
        let now = shell.clock.now_local();
        let ran = shell
            .run_extension_command("silownia", "tidy", &context, now, Vec::new())
            .expect("tidy");
        assert!(ran.ok, "{}", ran.message);
        assert_eq!(text(&fs), "# Linie\n\n- [[Przysiad]] 100 kg 3×5\n- dalej\n");
    }
}
