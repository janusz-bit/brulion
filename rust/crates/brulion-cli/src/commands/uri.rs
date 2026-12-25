//! `brulion://` addresses on the command line (`commands_uri.cpp`, docs/CLI.md "`brulion://`
//! addresses"; `brulion-automation`): `uri build` writes one (with the notebook's automation key
//! on request), `uri parse` reads one, `uri run` carries one out in the notebook headless (as
//! Android's background run does: no key needed — the command line writes anyway), `uri open`
//! hands one to the running app, which checks it as any link's.

use std::path::Path;

use brulion_automation::{
    Access, Action, Context as AutomationContext, KeyStore, KnownNotebook, MAX_PROMPT_LENGTH,
    Request, Writer, access_name, access_of, action_from_name, action_name, all_actions, build_uri,
    clean_prompt, execute, failure, known_parameters, match_notebook, parse_uri, plan,
    uri_error_code,
};
use brulion_notebook::{Edit, WriteOptions, WriteResult, WriteStatus};
use brulion_qtjson::{Object, Value, parse as parse_json};
use brulion_tr::tr;
use brulion_util::unicode::to_lower;
use brulion_vault::{StdFs, Vault};

use crate::commands::common::{fail_with, int, parts};
use crate::context::Call;
use crate::notes::trimmed;
use crate::types::{
    CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_REFUSED,
    EXIT_UNAVAILABLE, EXIT_USAGE,
};

/// The exit code of an automation error code (`automation/plan.h`, `uri.h`).
fn exit_for(error: &str) -> i32 {
    match error {
        "page_not_found" | "heading_not_found" | "block_not_found" | "template_not_found"
        | "unknown_notebook" => EXIT_NOT_FOUND,
        "exists" | "conflict" | "not_utf8" | "note_encrypted" | "ambiguous_notebook" => {
            EXIT_CONFLICT
        }
        "date_not_understood" | "recurrence_not_understood" => EXIT_PARSE,
        "needs_app" => EXIT_UNAVAILABLE,
        "failed" => EXIT_INTERNAL,
        _ => EXIT_USAGE,
    }
}

/// The address read, or the call's error (`2 bad_uri`).
fn read_uri(call: &mut Call<'_>) -> Option<Request> {
    let uri = trimmed(&call.text("uri")).to_owned();
    let parsed = parse_uri(&uri);
    let Some(request) = parsed.request else {
        let reason = uri_error_code(parsed.error);
        let mut details = Object::new();
        details.insert("reason", reason);
        details.insert("detail", parsed.detail.as_str());
        call.set_error(
            EXIT_USAGE,
            "bad_uri",
            &tr!(
                "brulion::cli",
                "Not a usable brulion:// address: %1",
                reason
            ),
            details,
        );
        return None;
    };
    Some(request)
}

/// Writes through the command's edit: the device's lock, `--dry-run`, History "cli".
struct CallWriter<'a, 'b> {
    call: &'a mut Call<'b>,
    written: Option<WriteResult>,
}

impl Writer for CallWriter<'_, '_> {
    fn edit(&mut self, path: &str, edit: Edit<'_>, options: &WriteOptions) -> WriteResult {
        if let Some(written) =
            self.call
                .edit(path, options.clone(), &mut |content, exists, _diag| {
                    edit(content, exists)
                })
        {
            self.written = Some(written.clone());
            return written;
        }
        let mut status = WriteStatus::Failed;
        if self
            .call
            .error
            .as_ref()
            .is_some_and(|e| e.code == "refused")
        {
            status = WriteStatus::Refused; // the plan says why (a heading gone meanwhile …)
            self.call.error = None;
        }
        WriteResult {
            status,
            path: path.to_owned(),
            ..WriteResult::default()
        }
    }
}

fn folder_name(root: &str) -> String {
    Path::new(root)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_owned()
}

pub(crate) fn uri_parse(call: &mut Call<'_>) -> CommandResult {
    let Some(request) = read_uri(call) else {
        return call.failed();
    };
    let mut params = Object::new();
    for (key, value) in &request.params {
        params.insert(key.as_str(), value.as_str());
    }
    let mut out = Object::new();
    out.insert("action", action_name(request.action));
    out.insert("access", access_name(access_of(&request)));
    out.insert("scheme", request.scheme.as_str());
    out.insert("params", params);
    out.insert("hasKey", !request.key.is_empty());
    let put = |out: &mut Object, key: &str, value: &str| {
        if !value.is_empty() {
            out.insert(key, value);
        }
    };
    put(&mut out, "vault", &request.vault);
    put(&mut out, "source", &request.source);
    put(&mut out, "id", &request.id);
    put(&mut out, "xSuccess", &request.x_success);
    put(&mut out, "xError", &request.x_error);
    put(&mut out, "xCancel", &request.x_cancel);
    let unknown = request.unknown_keys(&known_parameters(request.action));
    if !unknown.is_empty() {
        let mut details = Object::new();
        details.insert(
            "parameters",
            unknown
                .iter()
                .map(|s| Value::from(s.as_str()))
                .collect::<Vec<_>>(),
        );
        call.warn(
            "unknown_parameter",
            &tr!(
                "brulion::cli",
                "Brulion does not know these parameters: %1",
                unknown.join(", ")
            ),
            details,
        );
    }
    call.ok(out, action_name(request.action))
}

pub(crate) fn uri_build(call: &mut Call<'_>) -> CommandResult {
    let action_arg = call.str("action");
    let Some(action) = action_from_name(&action_arg) else {
        let all: Vec<Value> = all_actions()
            .into_iter()
            .map(|a| Value::from(action_name(a)))
            .collect();
        let mut details = Object::new();
        details.insert("actions", all);
        return call.fail(
            EXIT_USAGE,
            "unknown_action",
            &tr!("brulion::cli", "No such action: %1", action_arg),
            details,
        );
    };
    let mut r = Request {
        action,
        ..Request::default()
    };
    if call.flag("web") {
        r.scheme = "web+brulion".into();
    }
    if call.has("params") {
        let Ok(doc) = parse_json(call.str("params").as_bytes()) else {
            return call.fail(
                EXIT_USAGE,
                "bad_argument",
                &tr!("brulion::cli", "--params is a JSON object of strings"),
                Object::new(),
            );
        };
        let Some(object) = doc.as_object() else {
            return call.fail(
                EXIT_USAGE,
                "bad_argument",
                &tr!("brulion::cli", "--params is a JSON object of strings"),
                Object::new(),
            );
        };
        for (k, v) in object.iter() {
            let Some(s) = v.as_str() else {
                return call.fail(
                    EXIT_USAGE,
                    "bad_argument",
                    &tr!("brulion::cli", "--params is a JSON object of strings"),
                    Object::new(),
                );
            };
            r.params.push((to_lower(k.as_str()), s.to_owned()));
        }
    }
    for name in ["page", "title", "heading", "date"] {
        if call.has(name) {
            r.params.push((name.to_owned(), call.str(name)));
        }
    }
    // A prompt link (chat): the text is its prompt, without what nobody sees, at most 8 000
    // characters — as the app reads it.
    let mut cleaned = Object::new();
    let text = call.text("text");
    if !text.is_empty() {
        if r.action == Action::Chat {
            let prompt = clean_prompt(&text, MAX_PROMPT_LENGTH);
            r.params.push(("prompt".into(), prompt.text));
            if prompt.hidden > 0 {
                cleaned.insert("hidden", int(prompt.hidden));
            }
            if prompt.capped {
                cleaned.insert("capped", true);
            }
        } else {
            r.params.push(("text".into(), text));
        }
    }
    for name in ["due", "remind", "query", "partner"] {
        if call.has(name) {
            r.params.push((name.to_owned(), call.str(name)));
        }
    }
    let known = known_parameters(r.action);
    let unknown = r.unknown_keys(&known);
    if !unknown.is_empty() {
        let mut details = Object::new();
        details.insert(
            "parameters",
            unknown
                .iter()
                .map(|s| Value::from(s.as_str()))
                .collect::<Vec<_>>(),
        );
        details.insert(
            "known",
            known
                .iter()
                .map(|s| Value::from(s.as_str()))
                .collect::<Vec<_>>(),
        );
        return call.fail(
            EXIT_USAGE,
            "unknown_parameter",
            &tr!(
                "brulion::cli",
                "%1 does not take: %2",
                action_name(r.action),
                unknown.join(", ")
            ),
            details,
        );
    }
    // The notebook by its folder's name (the address works whichever notebook the app shows), and
    // its key on request.
    if call.flag("withKey") || call.flag("named") {
        if let Err(e) = call.ctx.resolve_vault() {
            return fail_with(e);
        }
        r.vault = folder_name(call.ctx.vault_root());
    }
    if call.flag("withKey") {
        let vault_id = Vault::id_for_path(&StdFs::new(), call.ctx.vault_root());
        let key = KeyStore::new(KeyStore::file_in(&call.ctx.app_data_dir())).key(&vault_id);
        if key.is_empty() {
            return call.fail(
                EXIT_NOT_FOUND,
                "no_key",
                &tr!(
                    "brulion::cli",
                    "The notebook has no automation key on this device: make one in the app (Settings → Automation; in Polish: Ustawienia → Automatyzacja)"
                ),
                Object::new(),
            );
        }
        r.key = key;
    }
    let uri = build_uri(&r);
    let mut out = Object::new();
    out.insert("uri", uri.as_str());
    out.insert("action", action_name(r.action));
    for (k, v) in cleaned.iter() {
        out.insert(k.clone(), v.clone());
    }
    call.ok(out, &uri)
}

pub(crate) fn uri_run(call: &mut Call<'_>) -> CommandResult {
    let Some(request) = read_uri(call) else {
        return call.failed();
    };
    if let Err(e) = call.ctx.resolve_vault() {
        return fail_with(e);
    }
    // An address that names another notebook is not run in this one.
    if !request.vault.is_empty() {
        let root = call.ctx.vault_root().to_owned();
        let matched = match_notebook(
            &request.vault,
            &[KnownNotebook {
                root: root.clone(),
                name: folder_name(&root),
            }],
        );
        if matched.index.is_none() {
            let mut details = Object::new();
            details.insert("vault", request.vault.as_str());
            return call.fail(
                EXIT_NOT_FOUND,
                "unknown_notebook",
                &tr!(
                    "brulion::cli",
                    "The address is for the notebook “%1”, not %2: give it with --vault",
                    request.vault,
                    root
                ),
                details,
            );
        }
    }
    let context = AutomationContext {
        now: call.ctx.now(),
        locale: call.ctx.locale(),
    };
    let built_plan = {
        let Some((vault, index)) = parts(call) else {
            return call.failed();
        };
        plan(&request, vault, index, &context)
    };
    if !built_plan.ok() {
        let mut details = Object::new();
        details.insert("detail", built_plan.detail.as_str());
        details.insert(
            "outcome",
            failure(&built_plan.error, &built_plan.detail, built_plan.action).to_json(),
        );
        return call.fail(
            exit_for(&built_plan.error),
            &built_plan.error,
            &tr!(
                "brulion::cli",
                "The address cannot be carried out: %1 (%2)",
                built_plan.error,
                built_plan.detail
            ),
            details,
        );
    }
    if built_plan.encrypted && built_plan.access == Access::Write {
        // (Answered as every command does, before the plan's own refusal.)
        if call.is_encrypted(&built_plan.path) {
            return call.failed();
        }
    }
    if built_plan.access == Access::Write && call.ctx.globals.read_only {
        return call.fail(
            EXIT_REFUSED,
            "read_only",
            &tr!("brulion::cli", "--read-only: the address writes"),
            Object::new(),
        );
    }
    let (outcome, written) = {
        let mut writer = CallWriter {
            call,
            written: None,
        };
        let outcome = execute(&built_plan, &mut writer, &request.id);
        (outcome, writer.written)
    };
    if call.error.is_some() {
        return call.failed();
    }
    if !outcome.ok {
        let mut details = Object::new();
        details.insert("outcome", outcome.to_json());
        return call.fail(
            exit_for(&outcome.error),
            &outcome.error,
            &tr!(
                "brulion::cli",
                "The address cannot be carried out: %1 (%2)",
                outcome.error,
                outcome.message
            ),
            details,
        );
    }
    let mut out = outcome.to_json();
    if let Some(w) = written {
        let write = call.write_json(&w);
        for (k, v) in write.iter() {
            if !out.contains_key(k.as_str()) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    call.ok(out, "")
}

pub(crate) fn uri_open(call: &mut Call<'_>) -> CommandResult {
    let Some(_request) = read_uri(call) else {
        return call.failed();
    };
    if call.dry_run() {
        let mut out = Object::new();
        out.insert("dryRun", true);
        out.insert("sent", "uri");
        return call.ok(out, "");
    }
    // Without brulion-ipc on the Rust side yet, the desktop app's single-instance socket is not
    // probed; report the exact same error code and details as when no desktop app is running.
    let mut gui = Object::new();
    gui.insert("running", false);
    let mut details = Object::new();
    details.insert("gui", gui);
    call.fail(
        EXIT_UNAVAILABLE,
        "app_not_running",
        &tr!(
            "brulion::cli",
            "Brulion is not running on this desktop (the app must run in this user session)"
        ),
        details,
    )
}
