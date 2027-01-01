//! The MCP server's protocol layer (`mcp.cpp`, `mcp_p.h`): JSON-RPC 2.0, one message per line on
//! standard input / output (the MCP stdio transport; requests up to 16 MiB), tools only.
//! [`McpDispatcher`] holds the methods — `initialize`, `ping`, `tools/list`, `tools/call` of the
//! handshake protocol (up to 2025-11-25) and the per-request one (2026-07-28: `_meta` on every
//! request, `server/discover`, no sessions) — shared with `mcp serve` over HTTP (later); [`serve`]
//! reads standard input.
//!
//! Not ported yet: the notebook staying open, watched and rescanned between calls (needs the
//! notebook watcher refresh), and `mcp serve`'s HTTPS transport with its sign-in.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, Read, Write};
use std::rc::Rc;

use brulion_app_shell::PluginManifestToolDto;
use brulion_crypto::encode_base64;
use brulion_extensions::Host;
use brulion_extensions::notebookhost::{DryWrite, NotebookHost, Options as HostOptions};
use brulion_notebook::WriteOptions;
use brulion_qt::arg;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_tr::tr;
use brulion_wasm_plugins::{
    ToolCallInput, ToolCallScope, ToolsPostExecuteInput, ToolsPostExecuteResult,
    ToolsPreExecuteInput, ToolsPreExecuteResult, WasmEngine, WasmLimits, WasmPlugin,
    run_tools_post_execute, run_tools_pre_execute,
};

use crate::commands::common::variant_json;
use crate::commands::wasm::{
    CliProfileQuery, plugin_mcp_tool_name, qt_to_serde, resolve_cli_profile, serde_to_qt_object,
};
use crate::context::Context;
use crate::execute::execute;
use crate::mcp_texts as texts;
use crate::output::{envelope, unified_diff};
use crate::registry::{Command, commands, input_schema, tool_name};
use crate::types::{
    CliError, CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_PARSE, EXIT_REFUSED, EXIT_USAGE,
};

/// The tools/list and server/discover answers stay fresh this long.
const TOOL_LIST_TTL_MS: i64 = 5 * 60 * 1000;

/// The longest request line read. A request is a tool call the agent's model wrote: at most some
/// 128 000 tokens, about 0.5 MB of text, 3 MB if the client escapes every character as `\uXXXX`
/// (a whole page for `page write`). A longer line is refused, skipped to its end without being
/// kept.
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

/// The per-request protocol's key in `params._meta`.
pub const PROTOCOL_VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

const CLIENT_CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";

/// What a caller may use (`McpPolicy`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpPolicy {
    pub read_only: bool,
    pub allow_destructive: bool,
    /// The tools that drive the running app (never over the network).
    pub app_control: bool,
    /// The running app's AI chat alone (`mcp --app-chat`, what every AI agent the app starts with
    /// Brulion's tools gets; `--app-control` has them too).
    pub app_chat: bool,
    /// No notebook tools: only the app's (`mcp --no-notes`: a thread of Code mode, working in a
    /// project and not in the notebook — docs/CODE.md).
    pub no_notes: bool,
    /// Over the network: no `app.*` tools at all, no paths of this computer.
    pub remote: bool,
    /// The app tools reach the app on another device through `acp serve`'s tunnel: its name
    /// ("" the app on this desktop).
    pub app_device: String,
    pub tunnelled: bool,
    /// Optional Layer 4 Agent Preset override (`brulion-cli mcp --preset <id>`).
    pub session_preset: Option<String>,
    /// Repeatable Layer 4 toolset overrides (`brulion-cli mcp --toolset <key>=on|off`).
    pub session_toolsets: BTreeMap<String, bool>,
}

/// Parses and validates `--preset` and repeatable `--toolset <plugin>:<toolset>=on|off` arguments
/// for `brulion-cli mcp` into Layer 4 session overrides.
pub(crate) fn parse_session_overrides(
    args: &Object,
) -> Result<(Option<String>, BTreeMap<String, bool>), CliError> {
    let raw_preset = args.value("preset").to_qstring().trim().to_owned();
    let session_preset = if raw_preset.is_empty() {
        None
    } else if brulion_app_shell::is_valid_preset_id(&raw_preset) {
        Some(raw_preset)
    } else {
        return Err(CliError::new(
            EXIT_USAGE,
            "bad_preset",
            tr!("brulion::cli", "Invalid preset id: %1", raw_preset),
        ));
    };

    let mut session_toolsets = BTreeMap::new();
    let raw_toolsets: Vec<String> = match args.value("toolset") {
        Value::Array(items) => items.iter().map(Value::to_qstring).collect(),
        Value::String(s) => vec![s.as_str().to_owned()],
        _ => Vec::new(),
    };
    for spec in raw_toolsets {
        let trimmed_spec = spec.trim();
        if trimmed_spec.is_empty() {
            continue;
        }
        let Some((raw_key, raw_val)) = trimmed_spec.rsplit_once('=') else {
            return Err(CliError::new(
                EXIT_USAGE,
                "bad_toolset",
                tr!(
                    "brulion::cli",
                    "Invalid --toolset `%1` (expected `<plugin>:<toolset>=on|off`)",
                    trimmed_spec
                ),
            ));
        };
        let key = raw_key.trim();
        if brulion_app_shell::parse_toolset_key(key).is_none() {
            return Err(CliError::new(
                EXIT_USAGE,
                "bad_toolset",
                tr!(
                    "brulion::cli",
                    "Invalid toolset key `%1` (expected `<plugin>:<toolset>=on|off`)",
                    key
                ),
            ));
        }
        let enabled = match raw_val.trim().to_ascii_lowercase().as_str() {
            "on" | "true" | "1" => true,
            "off" | "false" | "0" => false,
            _ => {
                return Err(CliError::new(
                    EXIT_USAGE,
                    "bad_toolset",
                    tr!(
                        "brulion::cli",
                        "Invalid --toolset state `%1` (expected on or off)",
                        raw_val.trim()
                    ),
                ));
            }
        };
        session_toolsets.insert(key.to_owned(), enabled);
    }

    Ok((session_preset, session_toolsets))
}

/// JSON-RPC and MCP error codes.
pub const MCP_PARSE_ERROR: i32 = -32700;
pub const MCP_INVALID_REQUEST: i32 = -32600;
pub const MCP_METHOD_NOT_FOUND: i32 = -32601;
pub const MCP_INVALID_PARAMS: i32 = -32602;
pub const MCP_INTERNAL_ERROR: i32 = -32603;
pub const MCP_HEADER_MISMATCH: i32 = -32020;
pub const MCP_MISSING_CAPABILITY: i32 = -32021;
pub const MCP_UNSUPPORTED_VERSION: i32 = -32022;

/// The handshake (`initialize`) versions, newest first: the first is offered for an unknown one.
pub fn legacy_versions() -> &'static [&'static str] {
    &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"]
}

/// The per-request versions, newest first.
pub fn modern_versions() -> &'static [&'static str] {
    &["2026-07-28"]
}

/// All of them, newest first.
pub fn mcp_protocol_versions() -> Vec<&'static str> {
    let mut all = modern_versions().to_vec();
    all.extend_from_slice(legacy_versions());
    all
}

/// The newest MCP protocol version these servers speak.
pub fn mcp_protocol_version() -> &'static str {
    modern_versions()[0]
}

fn string_list(values: &[&str]) -> Value {
    Value::Array(values.iter().map(|v| Value::from(*v)).collect())
}

/// What one message gives back (`McpDispatcher::Outcome`).
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// None for a notification.
    pub response: Option<Object>,
    /// For HTTP: 400, 404 … where the modern protocol says so.
    pub http_status: u16,
    /// `initialize`: the version agreed.
    pub negotiated: String,
    /// A per-request (2026-07-28) request.
    pub modern: bool,
}

impl Default for Outcome {
    fn default() -> Self {
        Outcome {
            response: None,
            http_status: 200,
            negotiated: String::new(),
            modern: false,
        }
    }
}

/// A JSON-RPC error response; a missing `id` is `null`, `data` is left out when undefined or null.
pub fn error_response(id: &Value, code: i32, message: &str, data: &Value) -> Object {
    let mut error = Object::new();
    error.insert("code", code);
    error.insert("message", message);
    let absent = data.is_undefined() || data.is_null();
    if !absent {
        error.insert("data", data.clone());
    }
    let mut o = Object::new();
    o.insert("jsonrpc", "2.0");
    o.insert(
        "id",
        if id.is_undefined() {
            Value::Null
        } else {
            id.clone()
        },
    );
    o.insert("error", error);
    o
}

/// A JSON-RPC result response.
pub fn result_response(id: &Value, result: Object) -> Object {
    let mut o = Object::new();
    o.insert("jsonrpc", "2.0");
    if !id.is_undefined() {
        o.insert("id", id.clone());
    }
    o.insert("result", result);
    o
}

/// Is the request (an object) one of the per-request protocol (`params._meta` names a protocol
/// version)?
pub fn is_modern(request: &Object) -> bool {
    request
        .value("params")
        .get("_meta")
        .as_object()
        .is_some_and(|meta| meta.contains_key(PROTOCOL_VERSION_KEY))
}

/// Is the command a tool under the policy?
pub fn offered(c: &Command, policy: &McpPolicy) -> bool {
    let d = c.def;
    if !d.mcp {
        return false;
    }
    // No notebook tools: only the app's.
    let app_tool = d.app_chat || d.app_control;
    if policy.no_notes && !app_tool {
        return false;
    }
    if policy.read_only && d.writes {
        return false;
    }
    if d.destructive && !policy.allow_destructive {
        return false;
    }
    // The app's own tools need --app-control; its chat's also --app-chat.
    let chat_allowed = d.app_chat && policy.app_chat;
    let app_allowed = policy.app_control || chat_allowed;
    if d.app_control && !app_allowed {
        return false;
    }
    // Over the network: nothing of this computer's app.
    !(policy.remote && (d.id.starts_with("app.") || d.app_control))
}

/// The command behind a tool name the policy offers.
pub fn find_tool(name: &str, policy: &McpPolicy) -> Option<&'static Command> {
    commands()
        .iter()
        .find(|c| offered(c, policy) && tool_name(c) == name)
}

/// The MCP methods over one context.
#[derive(Debug)]
pub struct McpDispatcher<'a> {
    ctx: &'a mut Context,
}

impl<'a> McpDispatcher<'a> {
    pub fn new(ctx: &'a mut Context) -> Self {
        ctx.serving = true;
        ctx.globals.dry_run = false;
        ctx.globals.stdin_text = false;
        McpDispatcher { ctx }
    }

    fn server_info() -> Object {
        let mut o = Object::new();
        o.insert("name", "brulion");
        o.insert("title", "Brulion notes");
        o.insert("version", env!("CARGO_PKG_VERSION"));
        o
    }

    /// For the agent, English like the tool descriptions (the registry's source texts): stable
    /// whatever the language of the help printed for people.
    fn instructions(&self, policy: &McpPolicy) -> String {
        let device = if policy.app_device.is_empty() {
            texts::NAME_UNKNOWN.to_owned()
        } else {
            format!("\"{}\"", policy.app_device)
        };
        let mut text = if policy.no_notes {
            texts::NO_NOTES_TOOLS.to_owned()
        } else {
            texts::NOTES_TOOLS.to_owned()
        };
        let root = self.ctx.vault_root();
        let names_notebook = !(policy.no_notes || root.is_empty());
        if names_notebook {
            if policy.remote {
                let name = root.rsplit('/').next().unwrap_or(root);
                text.push_str(&format!(" \"{name}\""));
            } else {
                text.push_str(&format!(" at {root}"));
            }
        }
        text.push_str(texts::RESULTS);
        if policy.app_control && policy.tunnelled {
            text.push_str(&arg(texts::APP_TUNNELLED, &[device.as_str()]));
        }
        if policy.app_control && !policy.tunnelled {
            text.push_str(texts::APP_LOCAL);
        }
        if policy.app_control {
            text.push_str(texts::APP_LIVE);
        }
        if policy.app_control || policy.app_chat {
            if policy.tunnelled {
                text.push_str(&arg(texts::CHAT_TUNNELLED, &[device.as_str()]));
            } else {
                text.push_str(texts::CHAT_LOCAL);
            }
            text.push_str(texts::CHAT_BODY);
            text.push_str(if policy.tunnelled {
                texts::SECRET_TUNNELLED
            } else {
                texts::SECRET_LOCAL
            });
            text.push_str(texts::CHAT_END);
        }
        if policy.read_only {
            text.push_str(texts::READ_ONLY);
        }
        text
    }

    fn host_options(&self) -> HostOptions {
        let now = self.ctx.now().datetime;
        let language = self.ctx.language();
        HostOptions {
            now: Some(Rc::new(move || now)),
            language: language.clone(),
            ui_language: language,
            dry_run: true,
            ..HostOptions::default()
        }
    }

    fn resolve_plugin_runtime(&mut self, policy: &McpPolicy) -> Option<McpPluginRuntime> {
        if policy.no_notes || policy.remote {
            return None;
        }
        if self.ctx.resolve_vault().is_err() {
            return None;
        }
        let language = self.ctx.language();
        let restricted_mode = self
            .ctx
            .env("BRULION_RESTRICTED_MODE")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let nb = self.ctx.notebook().ok()?;
        let (profile, discovered) = resolve_cli_profile(
            nb,
            &CliProfileQuery {
                project_id: None,
                thread_id: None,
                preset_id: None,
                session_preset_id: policy.session_preset.as_deref(),
                session_toolsets: &policy.session_toolsets,
                notes_access: !policy.no_notes,
                read_only: policy.read_only,
                restricted_mode,
                language: &language,
            },
        );

        let mut plugin_by_id: BTreeMap<String, WasmPlugin> = BTreeMap::new();
        for d in discovered {
            if let Some(wp) = d.plugin {
                plugin_by_id.insert(d.record.id, wp);
            }
        }

        let mut tools = Vec::new();
        for ts in &profile.effective_toolsets {
            if !ts.enabled {
                continue;
            }
            let Some(wp) = plugin_by_id.get(&ts.plugin_id) else {
                continue;
            };
            for tool in &ts.tools {
                if policy.read_only && tool.mutates {
                    continue;
                }
                if tool.mutates && !policy.allow_destructive {
                    continue;
                }
                let mcp_name = plugin_mcp_tool_name(&ts.plugin_id, &tool.name);
                tools.push(ResolvedMcpPluginTool {
                    mcp_name,
                    plugin_id: ts.plugin_id.clone(),
                    toolset_id: ts.toolset_id.clone(),
                    toolset_key: ts.key.clone(),
                    tool: tool.clone(),
                    plugin: wp.clone(),
                });
            }
        }

        let mut pre_seen = HashSet::new();
        let mut post_seen = HashSet::new();
        let mut pre_execute_plugins = Vec::new();
        let mut post_execute_plugins = Vec::new();
        for entry in &profile.middleware {
            if !entry.active {
                continue;
            }
            let Some(wp) = plugin_by_id.get(&entry.plugin_id) else {
                continue;
            };
            if entry.stage == "tools/pre-execute" && pre_seen.insert(entry.plugin_id.clone()) {
                pre_execute_plugins.push(wp.clone());
            } else if entry.stage == "tools/post-execute"
                && post_seen.insert(entry.plugin_id.clone())
            {
                post_execute_plugins.push(wp.clone());
            }
        }

        Some(McpPluginRuntime {
            tools,
            pre_execute_plugins,
            post_execute_plugins,
        })
    }

    fn run_pre_execute_middleware(
        &mut self,
        pre_plugins: &[WasmPlugin],
        input: &ToolsPreExecuteInput,
    ) -> ToolsPreExecuteResult {
        if pre_plugins.is_empty() {
            return ToolsPreExecuteResult {
                allowed: true,
                args: input.args.clone(),
                requires_user_confirmation: input.requires_user_confirmation,
                ..ToolsPreExecuteResult::default()
            };
        }
        let options = self.host_options();
        let Ok(nb) = self.ctx.notebook() else {
            return ToolsPreExecuteResult {
                allowed: false,
                deny_code: Some("middleware_error".to_owned()),
                deny_reason: Some(
                    "tools/pre-execute middleware failed closed: notebook unavailable".to_owned(),
                ),
                args: input.args.clone(),
                requires_user_confirmation: input.requires_user_confirmation,
                ..ToolsPreExecuteResult::default()
            };
        };
        nb.with_shared_parts(|vault, index| {
            let host: Rc<RefCell<dyn Host>> =
                Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
            let engine = WasmEngine::new();
            if let Err(err) = engine.start(host, WasmLimits::default()) {
                return ToolsPreExecuteResult {
                    allowed: false,
                    deny_code: Some("middleware_error".to_owned()),
                    deny_reason: Some(format!("WASM middleware engine failed to start: {err}")),
                    args: input.args.clone(),
                    requires_user_confirmation: input.requires_user_confirmation,
                    ..ToolsPreExecuteResult::default()
                };
            }
            for wp in pre_plugins {
                let loaded = engine.load(wp);
                if !loaded.ok() {
                    return ToolsPreExecuteResult {
                        allowed: false,
                        deny_code: Some("middleware_error".to_owned()),
                        deny_reason: Some(format!(
                            "{}: failed to load for tools/pre-execute: {}",
                            wp.id, loaded.error
                        )),
                        args: input.args.clone(),
                        requires_user_confirmation: input.requires_user_confirmation,
                        ..ToolsPreExecuteResult::default()
                    };
                }
            }
            run_tools_pre_execute(&engine, input)
        })
    }

    fn run_post_execute_middleware(
        &mut self,
        post_plugins: &[WasmPlugin],
        input: &ToolsPostExecuteInput,
    ) -> ToolsPostExecuteResult {
        if post_plugins.is_empty() {
            return ToolsPostExecuteResult {
                output: brulion_log::secrets().redact(&input.output),
                truncated: input.truncated,
                annotations: Vec::new(),
                redacted: false,
                warnings: Vec::new(),
                events: Vec::new(),
            };
        }
        let options = self.host_options();
        let Ok(nb) = self.ctx.notebook() else {
            return ToolsPostExecuteResult {
                output: brulion_log::secrets().redact(&input.output),
                truncated: input.truncated,
                annotations: Vec::new(),
                redacted: false,
                warnings: vec![
                    "tools/post-execute middleware skipped (notebook unavailable); failed open"
                        .to_owned(),
                ],
                events: Vec::new(),
            };
        };
        let mut res = nb.with_shared_parts(|vault, index| {
            let host: Rc<RefCell<dyn Host>> =
                Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
            let engine = WasmEngine::new();
            if let Err(err) = engine.start(host, WasmLimits::default()) {
                return ToolsPostExecuteResult {
                    output: input.output.clone(),
                    truncated: input.truncated,
                    annotations: Vec::new(),
                    redacted: false,
                    warnings: vec![format!(
                        "tools/post-execute engine start failed ({err}); failed open"
                    )],
                    events: Vec::new(),
                };
            }
            let mut load_warnings = Vec::new();
            for wp in post_plugins {
                let loaded = engine.load(wp);
                if !loaded.ok() {
                    load_warnings.push(format!(
                        "{}: failed to load for tools/post-execute ({}); failed open",
                        wp.id, loaded.error
                    ));
                }
            }
            let mut post = run_tools_post_execute(&engine, input);
            post.warnings.extend(load_warnings);
            post
        });
        res.output = brulion_log::secrets().redact(&res.output);
        res
    }

    fn apply_plugin_dry_writes(&mut self, writes: &[DryWrite]) -> Result<Vec<Value>, CliError> {
        if writes.is_empty() {
            return Ok(Vec::new());
        }
        let nb = self.ctx.notebook()?;
        let _lock = nb.lock(10_000).map_err(|msg| {
            CliError::new(
                crate::types::EXIT_UNAVAILABLE,
                "lock_timeout",
                tr!(
                    "brulion::cli",
                    "Could not acquire notebook write lock: %1",
                    msg
                ),
            )
        })?;
        let mut applied = Vec::with_capacity(writes.len());
        for w in writes {
            let options = WriteOptions {
                may_create: !w.existed,
                ..WriteOptions::default()
            };
            let before_expected = w.before.clone();
            let after_content = w.after.clone();
            let existed = w.existed;
            let mut conflict = false;
            let res = nb.edit(
                &w.path,
                &mut |current: &str, _exists: bool| {
                    if existed && current != before_expected {
                        conflict = true;
                        return None;
                    }
                    Some(after_content.clone())
                },
                &options,
            );
            if conflict {
                return Err(CliError::new(
                    EXIT_CONFLICT,
                    "concurrent_change",
                    tr!(
                        "brulion::cli",
                        "%1 kept changing while it was written: try again",
                        w.path
                    ),
                )
                .detail("path", w.path.as_str()));
            }
            match res.status {
                brulion_notebook::WriteStatus::Written
                | brulion_notebook::WriteStatus::Unchanged
                | brulion_notebook::WriteStatus::DryRun => {
                    let mut entry = Object::new();
                    entry.insert("path", res.path.as_str());
                    entry.insert("created", !existed);
                    entry.insert(
                        "changed",
                        res.status == brulion_notebook::WriteStatus::Written,
                    );
                    applied.push(Value::Object(entry));
                }
                _ => {
                    return Err(CliError::new(
                        EXIT_INTERNAL,
                        "write_failed",
                        format!("Could not write {}: {}", w.path, res.error),
                    )
                    .detail("path", w.path.as_str()));
                }
            }
        }
        Ok(applied)
    }

    fn tool_list(&mut self, policy: &McpPolicy) -> Value {
        let mut tools: Vec<Value> = Vec::new();
        let mut seen_names: HashSet<String> = HashSet::new();
        for c in commands() {
            if !offered(c, policy) {
                continue;
            }
            let name = tool_name(c);
            seen_names.insert(name.clone());
            let mut annotations = Object::new();
            annotations.insert("readOnlyHint", !c.def.writes);
            annotations.insert("destructiveHint", c.def.destructive);
            annotations.insert("openWorldHint", false);
            let mut tool = Object::new();
            tool.insert("name", name);
            tool.insert("title", c.name());
            tool.insert(
                "description",
                if c.def.help.is_empty() {
                    c.def.summary.to_owned()
                } else {
                    format!("{}. {}", c.def.summary, c.def.help)
                },
            );
            tool.insert("inputSchema", input_schema(c, true));
            tool.insert("annotations", annotations);
            tools.push(Value::Object(tool));
        }

        if let Some(plugin_rt) = self.resolve_plugin_runtime(policy) {
            for pt in plugin_rt.tools {
                if !seen_names.insert(pt.mcp_name.clone()) {
                    continue;
                }
                let mut schema = if pt.tool.input_schema.is_object() {
                    serde_to_qt_object(&pt.tool.input_schema)
                } else {
                    let mut s = Object::new();
                    s.insert("type", "object");
                    s.insert("properties", Object::new());
                    s
                };
                if !schema.contains_key("type") {
                    schema.insert("type", "object");
                }
                if pt.tool.mutates {
                    let mut props = schema.value("properties").to_object();
                    if !props.contains_key("dryRun") {
                        let mut dr = Object::new();
                        dr.insert("type", "boolean");
                        dr.insert(
                            "description",
                            "Check and preview changes without writing to the notebook",
                        );
                        props.insert("dryRun", dr);
                        schema.insert("properties", props);
                    }
                }
                let mut annotations = Object::new();
                annotations.insert("readOnlyHint", !pt.tool.mutates);
                annotations.insert("destructiveHint", pt.tool.mutates);
                annotations.insert("openWorldHint", false);
                let mut tool = Object::new();
                tool.insert("name", pt.mcp_name.as_str());
                tool.insert("title", format!("{}: {}", pt.plugin_id, pt.tool.name));
                tool.insert(
                    "description",
                    if pt.tool.description.trim().is_empty() {
                        format!("Plugin tool {} ({})", pt.tool.name, pt.toolset_key)
                    } else {
                        pt.tool.description.clone()
                    },
                );
                tool.insert("inputSchema", schema);
                tool.insert("annotations", annotations);
                tools.push(Value::Object(tool));
            }
        }
        Value::Array(tools)
    }

    /// One JSON-RPC message, parsed.
    pub fn handle(&mut self, request: &Object, policy: &McpPolicy) -> Outcome {
        let mut out = Outcome::default();
        let id = request.value("id").clone();
        let notification = !request.contains_key("id");
        let method = request.value("method").to_qstring();
        if request.value("jsonrpc").to_qstring() != "2.0" || method.is_empty() {
            // A response the client sent (this server sends no requests), or no JSON-RPC at all.
            let response = request.contains_key("result") || request.contains_key("error");
            if notification || response {
                return out;
            }
            out.response = Some(error_response(
                &id,
                MCP_INVALID_REQUEST,
                &tr!("brulion::cli", "Not a JSON-RPC 2.0 request"),
                &Value::Undefined,
            ));
            out.http_status = 400;
            return out;
        }
        let params = request.value("params").to_object();
        out.modern = method != "initialize" && is_modern(request);
        if out.modern {
            return self.handle_modern(&method, &id, notification, &params, policy, out);
        }
        // A notification (no id: initialized, cancelled, …) is never answered (JSON-RPC 2.0),
        // and the methods here that do something are requests: none runs for a notification.
        if notification || method.starts_with("notifications/") {
            return out;
        }
        match method.as_str() {
            "initialize" => {
                let asked = params.value("protocolVersion").to_qstring();
                out.negotiated = if legacy_versions().contains(&asked.as_str()) {
                    asked
                } else {
                    legacy_versions()[0].to_owned()
                };
                let mut tools = Object::new();
                tools.insert("listChanged", false);
                let mut capabilities = Object::new();
                capabilities.insert("tools", tools);
                let mut result = Object::new();
                result.insert("protocolVersion", out.negotiated.as_str());
                result.insert("capabilities", capabilities);
                result.insert("serverInfo", Self::server_info());
                result.insert("instructions", self.instructions(policy));
                out.response = Some(result_response(&id, result));
            }
            "ping" => out.response = Some(result_response(&id, Object::new())),
            "tools/list" => {
                let mut result = Object::new();
                result.insert("tools", self.tool_list(policy));
                out.response = Some(result_response(&id, result));
            }
            "tools/call" => {
                out.response = Some(match self.call_tool(&params, policy) {
                    Ok(result) => result_response(&id, result),
                    Err((code, message)) => error_response(&id, code, &message, &Value::Undefined),
                });
            }
            _ => {
                out.response = Some(error_response(
                    &id,
                    MCP_METHOD_NOT_FOUND,
                    &tr!("brulion::cli", "Method not found: %1", method),
                    &Value::Undefined,
                ));
            }
        }
        out
    }

    fn handle_modern(
        &mut self,
        method: &str,
        id: &Value,
        notification: bool,
        params: &Object,
        policy: &McpPolicy,
        mut out: Outcome,
    ) -> Outcome {
        let meta = params.value("_meta").to_object();
        let version = meta.value(PROTOCOL_VERSION_KEY);
        let supported = version
            .as_str()
            .is_some_and(|v| modern_versions().contains(&v));
        if !supported {
            let mut data = Object::new();
            data.insert("supported", string_list(&mcp_protocol_versions()));
            if !version.is_undefined() {
                data.insert("requested", version.clone());
            }
            out.response = Some(error_response(
                id,
                MCP_UNSUPPORTED_VERSION,
                &tr!("brulion::cli", "Unsupported protocol version"),
                &Value::Object(data),
            ));
            out.http_status = 400;
            return out;
        }
        if !meta.value(CLIENT_CAPABILITIES_KEY).is_object() {
            out.response = Some(error_response(
                id,
                MCP_INVALID_PARAMS,
                &tr!(
                    "brulion::cli",
                    "%1 is required in _meta",
                    CLIENT_CAPABILITIES_KEY
                ),
                &Value::Undefined,
            ));
            out.http_status = 400;
            return out;
        }
        if notification {
            return out;
        }
        let complete = |mut result: Object| {
            result.insert("resultType", "complete");
            let mut meta = Object::new();
            meta.insert(SERVER_INFO_KEY, Self::server_info());
            result.insert("_meta", meta);
            result_response(id, result)
        };
        match method {
            "server/discover" => {
                let mut tools = Object::new();
                tools.insert("listChanged", false);
                let mut capabilities = Object::new();
                capabilities.insert("tools", tools);
                let mut result = Object::new();
                result.insert("supportedVersions", string_list(modern_versions()));
                result.insert("capabilities", capabilities);
                result.insert("instructions", self.instructions(policy));
                result.insert("ttlMs", TOOL_LIST_TTL_MS);
                result.insert("cacheScope", "private");
                out.response = Some(complete(result));
            }
            "tools/list" => {
                let mut result = Object::new();
                result.insert("tools", self.tool_list(policy));
                result.insert("ttlMs", TOOL_LIST_TTL_MS);
                result.insert("cacheScope", "private");
                out.response = Some(complete(result));
            }
            "tools/call" => {
                out.response = Some(match self.call_tool(params, policy) {
                    Ok(result) => complete(result),
                    Err((code, message)) => error_response(id, code, &message, &Value::Undefined),
                });
            }
            "ping" => out.response = Some(complete(Object::new())),
            _ => {
                out.response = Some(error_response(
                    id,
                    MCP_METHOD_NOT_FOUND,
                    &tr!("brulion::cli", "Method not found: %1", method),
                    &Value::Undefined,
                ));
                out.http_status = 404;
            }
        }
        out
    }

    /// `tools/call`: the tool's envelope as text and as structured content, or a protocol error
    /// `(code, message)`.
    fn call_tool(&mut self, params: &Object, policy: &McpPolicy) -> Result<Object, (i32, String)> {
        let name = params.value("name").to_qstring();
        let builtin_cmd = find_tool(&name, policy);

        let raw_args = params.value("arguments");
        let acceptable = raw_args.is_undefined() || raw_args.is_null() || raw_args.is_object();
        if builtin_cmd.is_some() && !acceptable {
            return Err((
                MCP_INVALID_PARAMS,
                tr!("brulion::cli", "arguments must be an object"),
            ));
        }

        // Refresh notebook before resolving plugins or running commands so external changes are
        // visible immediately.
        if let Some(command) = builtin_cmd {
            if command.def.needs_vault
                || command.def.id == "info"
                || command.def.id.starts_with("wasm.")
            {
                self.ctx.refresh_notebook();
            }
        } else if !policy.no_notes && !policy.remote {
            self.ctx.refresh_notebook();
        }

        let plugin_rt = self.resolve_plugin_runtime(policy);
        let pre_plugins = plugin_rt
            .as_ref()
            .map(|rt| rt.pre_execute_plugins.clone())
            .unwrap_or_default();
        let post_plugins = plugin_rt
            .as_ref()
            .map(|rt| rt.post_execute_plugins.clone())
            .unwrap_or_default();

        // The caller's policy for this call (over HTTP it is the token's).
        self.ctx.globals.read_only = policy.read_only;
        self.ctx.globals.allow_destructive = policy.allow_destructive;
        self.ctx.remote_mcp = policy.remote;
        self.ctx.mcp_session_preset = policy.session_preset.clone();
        self.ctx.mcp_session_toolsets = policy.session_toolsets.clone();

        if let Some(command) = builtin_cmd {
            let mut args = raw_args.to_object();
            // MCP's own `dryRun` (inputSchema), no argument of the command. Another type than a
            // boolean (also "true") is refused: taken for false, it would write.
            let dry_run = args.remove("dryRun").unwrap_or(Value::Undefined);
            let result = if dry_run.is_bool() || dry_run.is_null() || dry_run.is_undefined() {
                let is_dry_run = dry_run.to_bool() && command.def.writes;
                let pre = self.run_pre_execute_middleware(
                    &pre_plugins,
                    &ToolsPreExecuteInput {
                        thread_id: String::new(),
                        turn_id: String::new(),
                        tool_name: name.clone(),
                        tool_source: "builtin".to_owned(),
                        toolset_key: None,
                        mutates: command.def.writes,
                        args: qt_to_serde(&Value::Object(args.clone())),
                        notes_access: !policy.no_notes,
                        read_only: policy.read_only || is_dry_run,
                        requires_user_confirmation: false,
                    },
                );
                if !pre.allowed {
                    let code = pre
                        .deny_code
                        .unwrap_or_else(|| "middleware_denied".to_owned());
                    let reason = pre
                        .deny_reason
                        .unwrap_or_else(|| "Tool call denied by middleware".to_owned());
                    CommandResult::failure(CliError::new(EXIT_REFUSED, &code, reason))
                } else {
                    let effective_args = if pre.args.is_object() {
                        serde_to_qt_object(&pre.args)
                    } else {
                        args
                    };
                    self.ctx.globals.dry_run = is_dry_run;
                    let mut res = execute(self.ctx, command, &effective_args);
                    self.ctx.globals.dry_run = false;
                    for w in pre.warnings {
                        let mut wo = Object::new();
                        wo.insert("code", "middleware");
                        wo.insert("message", w.as_str());
                        res.warnings.push(Value::Object(wo));
                    }
                    res
                }
            } else {
                CommandResult::failure(
                    CliError::new(
                        EXIT_USAGE,
                        "bad_argument",
                        tr!("brulion::cli", "%1 must be true or false", "dryRun"),
                    )
                    .detail("argument", "dryRun"),
                )
            };
            let mut envelope_json = envelope(self.ctx.vault_root(), Some(command), &result);
            let raw_text = to_json(&Value::Object(envelope_json.clone()), JsonFormat::Compact);
            let post = self.run_post_execute_middleware(
                &post_plugins,
                &ToolsPostExecuteInput {
                    thread_id: String::new(),
                    turn_id: String::new(),
                    tool_name: name,
                    ok: result.error.is_none(),
                    output: raw_text,
                    truncated: false,
                },
            );
            if !post.warnings.is_empty() {
                let mut warnings = envelope_json.value("warnings").to_array();
                for w in &post.warnings {
                    let mut wo = Object::new();
                    wo.insert("code", "middleware");
                    wo.insert("message", w.as_str());
                    warnings.push(Value::Object(wo));
                }
                envelope_json.insert("warnings", warnings);
            }
            let mut item = Object::new();
            item.insert("type", "text");
            item.insert("text", post.output);
            let mut content = vec![Value::Object(item)];
            // A screenshot (`app screenshot`) as a picture the agent can look at.
            const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
            if command.def.id == "app.screenshot" && result.error.is_none() {
                let path = result.value.get("path").to_qstring();
                if !path.is_empty()
                    && std::fs::metadata(&path).is_ok_and(|m| m.is_file())
                    && let Ok(file) = File::open(&path)
                {
                    let mut png = Vec::new();
                    if file
                        .take((MAX_IMAGE_BYTES + 1) as u64)
                        .read_to_end(&mut png)
                        .is_ok()
                        && png.len() <= MAX_IMAGE_BYTES
                        && png.starts_with(b"\x89PNG\r\n\x1a\n")
                    {
                        let mut image = Object::new();
                        image.insert("type", "image");
                        image.insert("data", encode_base64(&png));
                        image.insert("mimeType", "image/png");
                        content.push(Value::Object(image));
                    }
                }
            }
            let mut out = Object::new();
            out.insert("content", content);
            out.insert("structuredContent", envelope_json);
            out.insert("isError", result.error.is_some());
            return Ok(out);
        }

        // Dynamic approved+enabled plugin tool dispatch (`brulion_plugin_<plugin>_<tool>`).
        let Some(pt) = plugin_rt.and_then(|rt| rt.tools.into_iter().find(|t| t.mcp_name == name))
        else {
            return Err((
                MCP_INVALID_PARAMS,
                tr!("brulion::cli", "Unknown tool: %1", name),
            ));
        };
        if !acceptable {
            return Err((
                MCP_INVALID_PARAMS,
                tr!("brulion::cli", "arguments must be an object"),
            ));
        }

        let mut args = raw_args.to_object();
        let dry_run = args.remove("dryRun").unwrap_or(Value::Undefined);
        let result = if !(dry_run.is_bool() || dry_run.is_null() || dry_run.is_undefined()) {
            CommandResult::failure(
                CliError::new(
                    EXIT_USAGE,
                    "bad_argument",
                    tr!("brulion::cli", "%1 must be true or false", "dryRun"),
                )
                .detail("argument", "dryRun"),
            )
        } else {
            let is_dry_run = dry_run.to_bool() && pt.tool.mutates;
            let pre = self.run_pre_execute_middleware(
                &pre_plugins,
                &ToolsPreExecuteInput {
                    thread_id: String::new(),
                    turn_id: String::new(),
                    tool_name: pt.mcp_name.clone(),
                    tool_source: "plugin".to_owned(),
                    toolset_key: Some(pt.toolset_key.clone()),
                    mutates: pt.tool.mutates,
                    args: qt_to_serde(&Value::Object(args.clone())),
                    notes_access: !policy.no_notes,
                    read_only: policy.read_only || is_dry_run,
                    requires_user_confirmation: false,
                },
            );
            if !pre.allowed {
                let code = pre
                    .deny_code
                    .unwrap_or_else(|| "middleware_denied".to_owned());
                let reason = pre
                    .deny_reason
                    .unwrap_or_else(|| "Plugin tool call denied by middleware".to_owned());
                CommandResult::failure(CliError::new(EXIT_REFUSED, &code, reason))
            } else {
                let call_input = ToolCallInput {
                    args: pre.args,
                    scope: ToolCallScope {
                        thread_id: String::new(),
                        project: String::new(),
                        mode: "notes".to_owned(),
                        notes_access: !policy.no_notes,
                        read_only: policy.read_only || is_dry_run || !pt.tool.mutates,
                    },
                };
                let options = self.host_options();
                let exec_outcome = self.ctx.notebook().and_then(|nb| {
                    nb.with_shared_parts(|vault, index| {
                        let host = Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
                        let engine = WasmEngine::new();
                        if let Err(err) = engine.start(
                            Rc::clone(&host) as Rc<RefCell<dyn Host>>,
                            WasmLimits::default(),
                        ) {
                            return Err(CliError::new(EXIT_INTERNAL, "engine_unavailable", err));
                        }
                        let loaded = engine.load(&pt.plugin);
                        if !loaded.ok() {
                            return Err(CliError::new(EXIT_PARSE, "load_failed", loaded.error));
                        }
                        let call_res = engine.run_tool(
                            &pt.plugin.id,
                            &pt.toolset_id,
                            &pt.tool.name,
                            &call_input,
                        );
                        let writes = host.borrow().dry_writes().to_vec();
                        Ok((call_res, writes))
                    })
                });
                match exec_outcome {
                    Err(err) => CommandResult::failure(err),
                    Ok((call_res, _dry_writes)) if !call_res.ok() => {
                        CommandResult::failure(CliError::new(
                            EXIT_PARSE,
                            "plugin_tool_failed",
                            if call_res.error.is_empty() {
                                format!(
                                    "Plugin tool `{}` failed ({})",
                                    pt.mcp_name,
                                    call_res.status.name()
                                )
                            } else {
                                call_res.error
                            },
                        ))
                    }
                    Ok((call_res, dry_writes)) => {
                        let mut res_obj = Object::new();
                        res_obj.insert("pluginId", pt.plugin_id.as_str());
                        res_obj.insert("toolsetKey", pt.toolset_key.as_str());
                        res_obj.insert("tool", pt.tool.name.as_str());
                        res_obj.insert("value", variant_json(&call_res.value));
                        res_obj.insert("dryRun", is_dry_run);
                        let write_err = if pt.tool.mutates
                            && !policy.read_only
                            && policy.allow_destructive
                            && !is_dry_run
                        {
                            match self.apply_plugin_dry_writes(&dry_writes) {
                                Ok(applied) => {
                                    if !applied.is_empty() {
                                        res_obj.insert("writes", applied);
                                    }
                                    None
                                }
                                Err(err) => Some(err),
                            }
                        } else {
                            if !dry_writes.is_empty() {
                                let preview: Vec<Value> = dry_writes
                                    .iter()
                                    .map(|w| {
                                        let mut o = Object::new();
                                        o.insert("path", w.path.as_str());
                                        o.insert("created", !w.existed);
                                        o.insert(
                                            "diff",
                                            unified_diff(&w.before, &w.after, &w.path, &w.path)
                                                .as_str(),
                                        );
                                        Value::Object(o)
                                    })
                                    .collect();
                                res_obj.insert("writes", preview);
                            }
                            None
                        };
                        match write_err {
                            Some(err) => CommandResult::failure(err),
                            None => {
                                let mut warnings = Vec::new();
                                for w in pre.warnings {
                                    let mut wo = Object::new();
                                    wo.insert("code", "middleware");
                                    wo.insert("message", w.as_str());
                                    warnings.push(Value::Object(wo));
                                }
                                CommandResult {
                                    value: Value::Object(res_obj),
                                    warnings,
                                    error: None,
                                    text: String::new(),
                                    raw: false,
                                }
                            }
                        }
                    }
                }
            }
        };

        let mut envelope_json = envelope(self.ctx.vault_root(), None, &result);
        envelope_json.insert("command", pt.mcp_name.as_str());
        let raw_text = to_json(&Value::Object(envelope_json.clone()), JsonFormat::Compact);
        let post = self.run_post_execute_middleware(
            &post_plugins,
            &ToolsPostExecuteInput {
                thread_id: String::new(),
                turn_id: String::new(),
                tool_name: pt.mcp_name,
                ok: result.error.is_none(),
                output: raw_text,
                truncated: false,
            },
        );
        if !post.warnings.is_empty() {
            let mut warnings = envelope_json.value("warnings").to_array();
            for w in &post.warnings {
                let mut wo = Object::new();
                wo.insert("code", "middleware");
                wo.insert("message", w.as_str());
                warnings.push(Value::Object(wo));
            }
            envelope_json.insert("warnings", warnings);
        }
        let mut item = Object::new();
        item.insert("type", "text");
        item.insert("text", post.output);
        let mut out = Object::new();
        out.insert("content", vec![Value::Object(item)]);
        out.insert("structuredContent", envelope_json);
        out.insert("isError", result.error.is_some());
        Ok(out)
    }
}

struct ResolvedMcpPluginTool {
    mcp_name: String,
    plugin_id: String,
    toolset_id: String,
    toolset_key: String,
    tool: PluginManifestToolDto,
    plugin: WasmPlugin,
}

struct McpPluginRuntime {
    tools: Vec<ResolvedMcpPluginTool>,
    pre_execute_plugins: Vec<WasmPlugin>,
    post_execute_plugins: Vec<WasmPlugin>,
}

/// What was read of a line.
enum Line {
    Text(Vec<u8>),
    /// Longer than [`MAX_LINE_BYTES`] (skipped unread): its id is unknown.
    TooLong,
}

/// The next line of `input` without its line feed; a line over `limit` bytes is skipped to its
/// end without being kept. `None` at the end of input.
fn read_line(input: &mut dyn BufRead, limit: usize) -> std::io::Result<Option<Line>> {
    let mut line: Vec<u8> = Vec::new();
    let mut too_long = false;
    let mut any = false;
    loop {
        let (used, found) = {
            let buf = input.fill_buf()?;
            if buf.is_empty() {
                return Ok(if any {
                    Some(if too_long {
                        Line::TooLong
                    } else {
                        Line::Text(line)
                    })
                } else {
                    None
                });
            }
            any = true;
            let end = buf.iter().position(|&b| b == b'\n');
            let chunk = &buf[..end.unwrap_or(buf.len())];
            if !too_long {
                if line.len() + chunk.len() > limit {
                    too_long = true;
                    line = Vec::new(); // its memory freed now
                } else {
                    line.extend_from_slice(chunk);
                }
            }
            (chunk.len() + usize::from(end.is_some()), end.is_some())
        };
        input.consume(used);
        if found {
            return Ok(Some(if too_long {
                Line::TooLong
            } else {
                Line::Text(line)
            }));
        }
    }
}

fn send(output: &mut dyn Write, message: &Object) -> std::io::Result<()> {
    let mut text = to_json(&Value::Object(message.clone()), JsonFormat::Compact);
    text.push('\n');
    output.write_all(text.as_bytes())?;
    output.flush()
}

/// Is the line empty after `QByteArray::trimmed()`?
fn is_blank(line: &[u8]) -> bool {
    line.iter()
        .all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c))
}

/// Handles one request line: its answer, if any.
pub fn handle_line(
    dispatcher: &mut McpDispatcher<'_>,
    policy: &McpPolicy,
    line: &[u8],
) -> Option<Object> {
    if is_blank(line) {
        return None;
    }
    match parse(line) {
        Err(error) => Some(error_response(
            &Value::Undefined,
            MCP_PARSE_ERROR,
            &tr!("brulion::cli", "Parse error: %1", error.error_string()),
            &Value::Undefined,
        )),
        Ok(Value::Object(request)) => dispatcher.handle(&request, policy).response,
        Ok(_) => Some(error_response(
            &Value::Undefined,
            MCP_INVALID_REQUEST,
            &tr!("brulion::cli", "Expected one JSON-RPC request object"),
            &Value::Undefined,
        )),
    }
}

/// The MCP server on `input` / `output` (`brulion-cli mcp`): serves until the input ends and
/// returns the exit code. `Context::serving` is set.
pub fn serve(
    context: &mut Context,
    policy: &McpPolicy,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
) -> i32 {
    context.serving = true;
    // Open the notebook before the first request: its index is ready (warm) for the first call.
    // A missing notebook is reported by every tool call instead.
    if !policy.no_notes
        && context.resolve_vault().is_ok()
        && let Ok(nb) = context.notebook()
    {
        nb.index();
    }
    let mut dispatcher = McpDispatcher::new(context);
    loop {
        let line = match read_line(input, MAX_LINE_BYTES) {
            Ok(Some(line)) => line,
            Ok(None) | Err(_) => return 0,
        };
        let answer = match line {
            Line::Text(bytes) => handle_line(&mut dispatcher, policy, &bytes),
            Line::TooLong => Some(error_response(
                &Value::Undefined,
                MCP_INVALID_REQUEST,
                &tr!(
                    "brulion::cli",
                    "The request is longer than %1 bytes",
                    MAX_LINE_BYTES
                ),
                &Value::Undefined,
            )),
        };
        if let Some(answer) = answer
            && send(output, &answer).is_err()
        {
            return 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Cursor};

    use super::*;

    /// Every line of `input` read with `limit`, a line over it as `None`.
    fn lines(input: &[u8], capacity: usize, limit: usize) -> Vec<Option<String>> {
        let mut reader = BufReader::with_capacity(capacity, Cursor::new(input.to_vec()));
        let mut out = Vec::new();
        while let Some(line) = read_line(&mut reader, limit).expect("in memory") {
            out.push(match line {
                Line::Text(bytes) => Some(String::from_utf8(bytes).expect("UTF-8")),
                Line::TooLong => None,
            });
        }
        out
    }

    #[test]
    fn lines_up_to_the_limit() {
        // The limit is on the line's bytes: 4 fit, 5 are skipped to the line feed; a line cut
        // by the reader's buffer is still one line; the last line needs no line feed.
        for capacity in [1, 2, 3, 16] {
            assert_eq!(
                lines("abcd\nabcde\n\nżółw\nkoniec".as_bytes(), capacity, 4),
                vec![
                    Some("abcd".to_owned()),
                    None,
                    Some(String::new()),
                    None, // "żółw" is 7 bytes
                    None, // "koniec" is 6, and has no line feed
                ],
                "capacity {capacity}"
            );
        }
        assert_eq!(lines(b"", 4, 4), Vec::<Option<String>>::new());
        assert_eq!(lines(b"\n", 4, 4), vec![Some(String::new())]);
        assert_eq!(lines(b"a\n", 4, 4), vec![Some("a".to_owned())]);
        assert_eq!(lines(b"abcde", 2, 4), vec![None]);
    }

    #[test]
    fn blank_lines() {
        assert!(is_blank(b""));
        assert!(is_blank(b" \t\r\x0b\x0c"));
        assert!(!is_blank(b" {"));
    }
}
