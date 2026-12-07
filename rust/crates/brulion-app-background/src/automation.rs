//! Headless `brulion://` automation runner (`automationrun.h`, `automationrun.cpp`).
//!
//! Runs write automation requests (from Tasker, Automate, MacroDroid, `adb`, or a desktop/Tauri
//! background handler) while the app's UI is closed. Only writes authenticated with the
//! notebook's automation key are executed (`decide(access, policy, key, can_ask = false)`);
//! opening a view/page, extension commands, unkeyed requests, wrong keys, policy `Off`, or other
//! notebooks are refused without touching any file.

use std::sync::Arc;

use brulion_automation::{
    Access, Context, Decision, KnownNotebook, NotebookWriter, access_of, action_name, decide,
    execute, key_state, match_notebook, parse_uri, plan, policy_from_name, uri_error_code,
};
use brulion_dates::{Now, ui_locale_or};
use brulion_notebook::{Notebook, NotebookOptions};
use brulion_qtjson::Object;
use brulion_vault::{Vault, VaultClock, VaultFs};

use crate::host::{FsKeyLookup, KeyLookup, clock_zoned};

fn failure(error: &str, message: &str, id: &str, action: &str) -> Object {
    let mut out = Object::new();
    out.insert("ok", false);
    out.insert("error", error);
    out.insert("keyed", false);
    if !message.is_empty() {
        out.insert("message", message);
    }
    if !id.is_empty() {
        out.insert("id", id);
    }
    if !action.is_empty() {
        out.insert("action", action);
    }
    out
}

/// `QDir::isAbsolutePath`.
fn is_absolute_path(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with(":/") {
        return true;
    }
    cfg!(windows) && {
        let b = path.as_bytes();
        b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'/' || b[2] == b'\\')
    }
}

/// Carries out queued background automation jobs against the notebook last published by the app
/// (`brulion::background::AutomationRunner`).
///
/// Keeps the last opened [`Notebook`] alive across consecutive jobs for the same root so repeated
/// requests reuse its index without reparsing.
pub struct AutomationRunner {
    keys: Arc<dyn KeyLookup>,
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn VaultClock>,
    notebook: Option<Notebook>,
    root: String,
}

impl std::fmt::Debug for AutomationRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutomationRunner")
            .field("root", &self.root)
            .field("has_notebook", &self.notebook.is_some())
            .finish_non_exhaustive()
    }
}

impl AutomationRunner {
    /// Creates a runner reading automation keys from `<app_data_dir>/secrets/automation-keys.json`
    /// through `fs`.
    pub fn new(
        app_data_dir: impl AsRef<str>,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn VaultClock>,
    ) -> Self {
        let keys: Arc<dyn KeyLookup> =
            Arc::new(FsKeyLookup::in_app_data(fs.clone(), app_data_dir.as_ref()));
        Self::with_keys(keys, fs, clock)
    }

    /// Creates a runner with a custom [`KeyLookup`] implementation.
    pub fn with_keys(
        keys: Arc<dyn KeyLookup>,
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn VaultClock>,
    ) -> Self {
        Self {
            keys,
            fs,
            clock,
            notebook: None,
            root: String::new(),
        }
    }

    /// Root folder of the currently cached open notebook, or `""` when none is open.
    pub fn open_root(&self) -> &str {
        &self.root
    }

    /// Closes the cached notebook (flushing its index cache if appropriate).
    pub fn close_notebook(&mut self) {
        self.notebook = None;
        self.root.clear();
    }

    /// Carries out one job (`{ uri, id?, target: { root, stateDir, name, policy, language,
    /// followOutsideLinks, remindersOn } }`); never panics, always returns a result JSON object.
    pub fn run(&mut self, job: &Object) -> Object {
        let raw_id = job.value("id").to_qstring();
        let id = brulion_qt::left(&raw_id, 200);
        let parsed = parse_uri(&job.value("uri").to_qstring());
        let Some(request) = parsed.request else {
            return failure("bad_uri", uri_error_code(parsed.error), id, "");
        };

        let action = action_name(request.action);
        let request_id = if request.id.is_empty() {
            id.to_owned()
        } else {
            request.id.clone()
        };

        let target = job.value("target").as_object().cloned().unwrap_or_default();
        let root = target.value("root").to_qstring();
        if root.is_empty() || !is_absolute_path(&root) {
            return failure(
                "no_notebook",
                "Brulion has not opened a notebook on this device yet",
                &request_id,
                action,
            );
        }

        let target_name = target.value("name").to_qstring();
        let policy = policy_from_name(&target.value("policy").to_qstring());
        if !request.vault.is_empty() {
            let matched = match_notebook(
                &request.vault,
                &[KnownNotebook {
                    root: root.clone(),
                    name: target_name.clone(),
                }],
            );
            if matched.index.is_none() {
                return failure("unknown_notebook", &request.vault, &request_id, action);
            }
        }

        let vault_id = Vault::id_for_path(self.fs.as_ref(), &root);
        let stored_key = self.keys.key(&vault_id);
        let key = key_state(&request.key, &stored_key);
        let access = access_of(&request);
        let verdict = decide(access, policy, key, false);
        if verdict.decision == Decision::Refuse {
            return failure(&verdict.error, "", &request_id, action);
        }
        // Opening and extension commands need the app's window.
        if access != Access::Write {
            return failure("needs_app", "", &request_id, action);
        }

        if self.notebook.is_none() || self.root != root {
            let options = NotebookOptions {
                state_dir: target.value("stateDir").to_qstring(),
                // This device's own edit, as in the app (not "cli").
                history_reason: String::new(),
                follow_outside_links: target.value("followOutsideLinks").to_bool(),
                ..NotebookOptions::default()
            };
            match Notebook::open(&root, options, self.fs.clone(), self.clock.clone()) {
                Ok(nb) => {
                    self.notebook = Some(nb);
                    self.root = root.clone();
                }
                Err((_, error)) => {
                    self.notebook = None;
                    self.root.clear();
                    log::warn!(
                        target: "brulion.automation",
                        "Cannot open the notebook: {error}"
                    );
                    return failure("no_notebook", &error, &request_id, action);
                }
            }
        }

        let Some(notebook) = self.notebook.as_mut() else {
            return failure("no_notebook", "", &request_id, action);
        };

        let now = Now::from(&clock_zoned(self.clock.as_ref()));
        let locale = ui_locale_or(&target.value("language").to_qstring());
        let context = Context { now, locale };
        let planned = {
            let (vault, index) = notebook.vault_and_index();
            index.set_time_zone(self.clock.time_zone());
            plan(&request, vault, index, &context)
        };
        let mut writer = NotebookWriter::new(notebook);
        let outcome = execute(&planned, &mut writer, &request_id);
        log::info!(
            target: "brulion.automation",
            "{action}: {}",
            if outcome.ok { "done" } else { outcome.error.as_str() }
        );

        let mut out = outcome.to_json();
        out.insert("keyed", true);
        out.insert("vault", vault_id.as_str());
        out.insert("name", target_name.as_str());
        out.insert("remindersOn", target.value("remindersOn").to_bool_or(true));
        if !outcome.path.is_empty() {
            out.insert("file", brulion_qt::dir_file_path(&root, &outcome.path));
        }
        out
    }
}
