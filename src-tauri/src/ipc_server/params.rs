//! Pure parameter mapping, command/view aliases, theme token parsing, and response formatters.

use std::sync::OnceLock;

use brulion_app_shell::RpcError;
use brulion_extensions::appapi::{ThemeLayer, ThemeTokenKind, theme_layer_from, theme_tokens};
use brulion_extensions::host::{Variant, VariantMap};
use brulion_ipc::protocol::control_error;
use serde::Deserialize;

use crate::extensions_vm::ExtensionRuntimeDto;

use super::DOCS_COMMAND;
use super::bridge::MethodFailure;

// ---------------------------------------------------------------------------
// Pure Parameter Mapping & Response Formatting Helpers (unit-tested)
// ---------------------------------------------------------------------------

/// Maps a CLI/protocol view name (including Qt aliases such as `"journals"` and `"home"`) to
/// the frontend's `DestinationKind` string (`web/src/rpc/protocol.ts`).
pub fn map_view_to_destination(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "journal" | "journals" | "home" | "today" => Some("journal"),
        "calendar" => Some("calendar"),
        "tasks" => Some("tasks"),
        "flashcards" | "cards" => Some("flashcards"),
        "habits" => Some("habits"),
        "gym" => Some("gym"),
        "canvas" => Some("canvas"),
        "bases" => Some("bases"),
        "allpages" | "all-pages" | "all_pages" | "pages" => Some("allPages"),
        "tags" | "tag" => Some("tags"),
        "graph" => Some("graph"),
        "search" => Some("search"),
        "attachments" => Some("attachments"),
        "agents" | "chat" | "chats" | "code" => Some("agents"),
        "projects" => Some("projects"),
        "extensions" => Some("extensions"),
        "extension" | "ext" => Some("extension"),
        "settings" => Some("settings"),
        "page" => Some("page"),
        "pdf" => Some("pdf"),
        "webviewer" | "web-viewer" | "web_viewer" | "web" => Some("webViewer"),
        _ => None,
    }
}

/// Parsed `navigate` request parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedNavigate {
    pub destination: &'static str,
    pub side: bool,
    pub page_id: Option<String>,
    pub date: Option<String>,
    pub tag: Option<String>,
    pub block_id: Option<String>,
    pub line: Option<i64>,
    pub heading: Option<String>,
    pub thread_id: Option<String>,
    pub project: Option<String>,
    pub canvas_id: Option<String>,
    pub base_id: Option<String>,
    pub file_path: Option<String>,
    pub url: Option<String>,
    pub query: Option<String>,
    pub extension_id: Option<String>,
    pub view_id: Option<String>,
}

impl ParsedNavigate {
    /// Builds the `NavigateTarget` JSON object understood by `web/src/store/appStore.ts`.
    pub fn to_target_json(&self) -> serde_json::Value {
        let mut obj = serde_json::Map::new();
        obj.insert(
            "destination".to_owned(),
            serde_json::Value::String(self.destination.to_owned()),
        );
        if let Some(v) = &self.page_id {
            obj.insert("pageId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.block_id {
            obj.insert("blockId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = self.line {
            obj.insert("line".to_owned(), serde_json::Value::from(v));
        }
        if let Some(v) = &self.heading {
            obj.insert("heading".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.thread_id {
            obj.insert("threadId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.project {
            obj.insert("project".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.tag {
            obj.insert("tag".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.date {
            obj.insert("date".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.canvas_id {
            obj.insert("canvasId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.base_id {
            obj.insert("baseId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.file_path {
            obj.insert("filePath".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.url {
            obj.insert("url".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.query {
            obj.insert("query".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.extension_id {
            obj.insert(
                "extensionId".to_owned(),
                serde_json::Value::String(v.clone()),
            );
        }
        if let Some(v) = &self.view_id {
            obj.insert("viewId".to_owned(), serde_json::Value::String(v.clone()));
        }
        serde_json::Value::Object(obj)
    }

    /// Builds the canonical route object returned to `brulion-cli`.
    pub fn to_route_json(&self) -> serde_json::Value {
        let mut obj = serde_json::Map::new();
        obj.insert(
            "view".to_owned(),
            serde_json::Value::String(self.destination.to_owned()),
        );
        if let Some(v) = &self.page_id {
            obj.insert("path".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.date {
            obj.insert("date".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.tag {
            obj.insert("tag".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.block_id {
            obj.insert("blockId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = self.line {
            obj.insert("line".to_owned(), serde_json::Value::from(v));
        }
        if let Some(v) = &self.heading {
            obj.insert("heading".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.query {
            obj.insert("query".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.project {
            obj.insert("project".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.thread_id {
            obj.insert("threadId".to_owned(), serde_json::Value::String(v.clone()));
        }
        if let Some(v) = &self.extension_id {
            obj.insert(
                "extensionId".to_owned(),
                serde_json::Value::String(v.clone()),
            );
        }
        if let Some(v) = &self.view_id {
            obj.insert("viewId".to_owned(), serde_json::Value::String(v.clone()));
        }
        serde_json::Value::Object(obj)
    }
}

fn opt_trimmed_str(
    obj: &serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> Option<String> {
    for &k in keys {
        if let Some(s) = obj.get(k).and_then(serde_json::Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// Parses `navigate` parameters (`route` as a view name or `{view, …}` object, plus optional
/// `side`; falls back to top-level `to`/`destination`/`view` if `route` is omitted).
pub fn parse_navigate_params(
    params: &serde_json::Value,
) -> Result<ParsedNavigate, (String, String)> {
    let side = params
        .get("side")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);

    if let Some(route) = params.get("route") {
        match route {
            serde_json::Value::String(raw) => {
                let trimmed = raw.trim();
                let Some(dest) = map_view_to_destination(trimmed) else {
                    return Err((
                        control_error::BAD_PARAMS.to_owned(),
                        format!("Unknown view `{trimmed}`"),
                    ));
                };
                return Ok(ParsedNavigate {
                    destination: dest,
                    side,
                    page_id: None,
                    date: None,
                    tag: None,
                    block_id: None,
                    line: None,
                    heading: None,
                    thread_id: None,
                    project: None,
                    canvas_id: None,
                    base_id: None,
                    file_path: None,
                    url: None,
                    query: None,
                    extension_id: None,
                    view_id: None,
                });
            }
            serde_json::Value::Object(obj) => {
                let raw_view = opt_trimmed_str(obj, &["view", "destination"]).ok_or_else(|| {
                    (
                        control_error::BAD_PARAMS.to_owned(),
                        "navigate route object requires `view`".to_owned(),
                    )
                })?;
                let Some(dest) = map_view_to_destination(&raw_view) else {
                    return Err((
                        control_error::BAD_PARAMS.to_owned(),
                        format!("Unknown view `{raw_view}`"),
                    ));
                };
                let page_id = opt_trimmed_str(obj, &["pageId", "path", "page"]);
                let date = opt_trimmed_str(obj, &["date"]);
                let tag =
                    opt_trimmed_str(obj, &["tag"]).map(|t| t.trim_start_matches('#').to_owned());
                let block_id = opt_trimmed_str(obj, &["blockId"])
                    .map(|b| b.trim_start_matches('^').to_owned())
                    .filter(|b| !b.is_empty());
                let line = obj.get("line").and_then(serde_json::Value::as_i64);
                let heading = opt_trimmed_str(obj, &["heading"]);
                let thread_id = opt_trimmed_str(obj, &["threadId"]);
                let project = opt_trimmed_str(obj, &["project"]);
                let canvas_id = opt_trimmed_str(obj, &["canvasId"]);
                let base_id = opt_trimmed_str(obj, &["baseId"]);
                let file_path = opt_trimmed_str(obj, &["filePath"]);
                let url = opt_trimmed_str(obj, &["url"]);
                let query = opt_trimmed_str(obj, &["query"]);
                let extension_id = opt_trimmed_str(obj, &["extensionId", "extension", "ext"]);
                let view_id =
                    opt_trimmed_str(obj, &["viewId", "extensionView", "viewName", "name"]);
                return Ok(ParsedNavigate {
                    destination: dest,
                    side,
                    page_id,
                    date,
                    tag,
                    block_id,
                    line,
                    heading,
                    thread_id,
                    project,
                    canvas_id,
                    base_id,
                    file_path,
                    url,
                    query,
                    extension_id,
                    view_id,
                });
            }
            _ => {
                return Err((
                    control_error::BAD_PARAMS.to_owned(),
                    "navigate `route` must be a view name or an object".to_owned(),
                ));
            }
        }
    }

    // Legacy fallback if called directly without `route` wrapper.
    let fallback = params
        .get("to")
        .or_else(|| params.get("destination"))
        .or_else(|| params.get("view"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                control_error::BAD_PARAMS.to_owned(),
                "navigate requires `route`".to_owned(),
            )
        })?;
    let Some(dest) = map_view_to_destination(fallback) else {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            format!("Unknown view `{fallback}`"),
        ));
    };
    Ok(ParsedNavigate {
        destination: dest,
        side,
        page_id: None,
        date: None,
        tag: None,
        block_id: None,
        line: None,
        heading: None,
        thread_id: None,
        project: None,
        canvas_id: None,
        base_id: None,
        file_path: None,
        url: None,
        query: None,
        extension_id: None,
        view_id: None,
    })
}

/// Parsed `open` request parameters (`ref` default `"today"`, `line`, `blockId`, `heading`, `side`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedOpenParams {
    pub raw_ref: String,
    pub line: Option<i64>,
    pub block_id: Option<String>,
    pub heading: Option<String>,
    pub side: bool,
}

/// Parses `open` parameters from the CLI protocol (`ref`, `line`, `blockId`, `heading`, `side`),
/// defaulting `ref` to `"today"` and accepting legacy `path`/`page` aliases.
pub fn parse_open_params(params: &serde_json::Value) -> ParsedOpenParams {
    let raw_ref = params
        .get("ref")
        .or_else(|| params.get("path"))
        .or_else(|| params.get("page"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("today")
        .to_owned();
    let line = params.get("line").and_then(serde_json::Value::as_i64);
    let block_id = params
        .get("blockId")
        .and_then(serde_json::Value::as_str)
        .map(|s| s.trim().trim_start_matches('^').to_owned())
        .filter(|s| !s.is_empty());
    let heading = params
        .get("heading")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let side = params
        .get("side")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    ParsedOpenParams {
        raw_ref,
        line,
        block_id,
        heading,
        side,
    }
}

#[derive(Debug, Clone, Deserialize)]
struct UiOnlyCommandsFile {
    commands: Vec<UiOnlyCommandEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct UiOnlyCommandEntry {
    pub(super) id: String,
    title: String,
    subtitle: String,
    shortcut: String,
    group: String,
    #[serde(default)]
    aliases: Vec<String>,
}

/// Canonical UI-only commands shared with `web/src/shell/uiPaletteActions.ts` and
/// `web/src/shell/CommandPalette.tsx` (`web/src/shell/ipcUiCommands.json`).
pub(super) fn ui_only_commands() -> &'static [UiOnlyCommandEntry] {
    static CATALOG: OnceLock<Vec<UiOnlyCommandEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let parsed: UiOnlyCommandsFile =
            serde_json::from_str(include_str!("../../../web/src/shell/ipcUiCommands.json"))
                .expect("web/src/shell/ipcUiCommands.json must be valid JSON");
        parsed.commands
    })
}

/// Returns `true` when `canonical_id` is a WebView UI-only command listed in
/// `web/src/shell/ipcUiCommands.json`.
pub fn is_ui_only_command(canonical_id: &str) -> bool {
    let trimmed = canonical_id.trim();
    ui_only_commands().iter().any(|c| c.id == trimmed)
}

const DESKTOP_IMAGE_COMMANDS: &[(&str, &str, &str)] = &[
    (
        "vault-copy-image",
        "Copy notebook image to clipboard",
        "Copy a vault-relative image to the OS clipboard (arg: vault-relative path)",
    ),
    (
        "vault-reveal-image",
        "Reveal notebook image in folder",
        "Show a vault-relative image in the OS file manager (arg: vault-relative path)",
    ),
];

const DESKTOP_VAULT_OS_COMMANDS: &[(&str, &str, &str)] = &[
    (
        "vault-reveal-path",
        "Reveal notebook path in folder",
        "Show a vault-relative note or folder in the OS file manager (arg: vault-relative path; empty string for notebook root)",
    ),
    (
        "vault-open-external-file",
        "Open notebook file in default app",
        "Open a vault-relative regular file in the OS default application (arg: vault-relative path)",
    ),
];

/// Parses `vault-copy-image` / `vault-reveal-image` in either structured form
/// (`{ id: "vault-copy-image", arg: "assets/pic.png" }`) or inline prefix form
/// (`{ id: "vault-copy-image:assets/pic.png" }`).
pub fn parse_ipc_image_command<'a>(
    raw_id: &'a str,
    raw_arg: Option<&'a str>,
) -> Option<(&'static str, Option<&'a str>)> {
    let trimmed = raw_id.trim();
    if trimmed == "vault-copy-image" {
        return Some(("vault-copy-image", raw_arg));
    }
    if let Some(rest) = trimmed.strip_prefix("vault-copy-image:") {
        let path = rest.trim();
        return Some((
            "vault-copy-image",
            (!path.is_empty()).then_some(path).or(raw_arg),
        ));
    }
    if trimmed == "vault-reveal-image" {
        return Some(("vault-reveal-image", raw_arg));
    }
    if let Some(rest) = trimmed.strip_prefix("vault-reveal-image:") {
        let path = rest.trim();
        return Some((
            "vault-reveal-image",
            (!path.is_empty()).then_some(path).or(raw_arg),
        ));
    }
    None
}

/// Parses `vault-reveal-path` / `vault-open-external-file` in either structured form
/// (`{ id: "vault-reveal-path", arg: "Notes/a.md" }`) or inline prefix form
/// (`{ id: "vault-reveal-path:Notes/a.md" }`).
pub fn parse_ipc_vault_os_command<'a>(
    raw_id: &'a str,
    raw_arg: Option<&'a str>,
) -> Option<(&'static str, Option<&'a str>)> {
    let trimmed = raw_id.trim();
    for cmd in ["vault-reveal-path", "vault-open-external-file"] {
        if trimmed == cmd {
            return Some((cmd, raw_arg));
        }
        if let Some(rest) = trimmed.strip_prefix(cmd).and_then(|s| s.strip_prefix(':')) {
            let path = rest.trim();
            return Some((cmd, Some(path).filter(|p| !p.is_empty()).or(raw_arg)));
        }
    }
    None
}

/// Maps `crate::image_actions` error prefixes (`ENOENT:`, `EINVAL:`, `EFBIG:`) onto control
/// protocol error codes without swallowing vault-jail rejections.
pub(super) fn map_image_action_error(err: String) -> MethodFailure {
    let trimmed = err.trim();
    if trimmed.starts_with("ENOENT:") {
        MethodFailure::new(control_error::NOT_FOUND, trimmed)
            .with_details(serde_json::json!({ "param": "arg" }))
    } else if trimmed.starts_with("EINVAL:") || trimmed.starts_with("EFBIG:") {
        MethodFailure::new(control_error::BAD_PARAMS, trimmed)
            .with_details(serde_json::json!({ "param": "arg" }))
    } else if trimmed.contains("No active notebook is open")
        || trimmed.contains("Backend state is not initialized")
    {
        MethodFailure::new(control_error::NOT_READY, trimmed)
    } else {
        MethodFailure::new(control_error::FAILED, trimmed)
    }
}

/// Maps `crate::vault_os_actions` errors onto control protocol error codes, surfacing App Lock
/// refusals (`EACCES:`) as `refused` and directory/traversal rejections (`EISDIR:`, `EINVAL:`)
/// as `bad_params`.
pub(super) fn map_vault_os_action_error(err: String) -> MethodFailure {
    let trimmed = err.trim();
    if trimmed.starts_with("EACCES:") {
        MethodFailure::new(control_error::REFUSED, trimmed)
    } else if trimmed.starts_with("EISDIR:") {
        MethodFailure::new(control_error::BAD_PARAMS, trimmed)
            .with_details(serde_json::json!({ "param": "arg" }))
    } else {
        map_image_action_error(err)
    }
}

/// Maps legacy Qt dotted palette command IDs (e.g. `journal.today`, `go.calendar`, `theme.toggle`)
/// and UI-only palette option aliases (`lifecycle-weekly`, `restored-toggle-inspector`, …) to
/// their canonical command IDs.
pub fn resolve_command_id(raw: &str) -> &str {
    let trimmed = raw.trim();
    match trimmed {
        "journal.today" | "go.journal" | "go.journals" | "journals.today" => "go-journal",
        "go.calendar" => "go-calendar",
        "go.tasks" => "go-tasks",
        "go.flashcards" | "go.cards" => "go-flashcards",
        "go.habits" => "go-habits",
        "go.gym" => "go-gym",
        "go.canvas" => "go-canvas",
        "go.bases" => "go-bases",
        "go.pages" | "go.allPages" | "go.all-pages" => "go-all-pages",
        "go.tags" => "go-tags",
        "go.graph" => "go-graph",
        "go.search" => "go-search",
        "go.attachments" => "go-attachments",
        "go.agents" | "go.chat" | "go.code" => "go-agents",
        "go.projects" => "go-projects",
        "go.extensions" => "go-extensions",
        "go.settings" => "go-settings",
        "go.web" | "go.webViewer" | "go.web-viewer" => "go-web-viewer",
        "theme.toggle" => "toggle-theme",
        "outline.toggle" => "toggle-outline-style",
        "focus.toggle" | "view.focus" => "toggle-focus",
        "page.new" => "new-page",
        "folder.new" => "new-folder",
        "tab.new" => "new-tab",
        "page.move" => "move-page",
        "note.unique" | "page.unique" => "unique-note",
        "note.random" | "page.random" => "random-note",
        "sync.now" => "sync-now",
        "backup.now" => "backup-now",
        "vault.switch" => "switch-vault",
        "docs.open" | "help.docs" | "toggle-docs" => DOCS_COMMAND,
        other => {
            for entry in ui_only_commands() {
                if entry.id == other || entry.aliases.iter().any(|a| a == other) {
                    return entry.id.as_str();
                }
            }
            other
        }
    }
}

/// Shapes `commands.list` output from `brulion-app-shell` into the CLI's expected
/// `{ commands: [{ id, title, subtitle, shortcut, enabled, ... }] }` contract, including all
/// UI-only `CommandPalette` actions and desktop vault-image commands.
pub fn format_commands_response(raw: &serde_json::Value) -> serde_json::Value {
    let mut seen = std::collections::HashSet::<String>::new();
    let mut entries = raw
        .get("commands")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .map(|cmd| {
                    let id = cmd
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    if !id.is_empty() {
                        seen.insert(id.to_owned());
                    }
                    let title = cmd
                        .get("title")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let subtitle = cmd
                        .get("description")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let shortcut = cmd
                        .get("shortcut")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let group = cmd.get("group").cloned().unwrap_or(serde_json::Value::Null);
                    serde_json::json!({
                        "id": id,
                        "title": title,
                        "subtitle": subtitle,
                        "shortcut": shortcut,
                        "enabled": true,
                        "group": group,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    for ui in ui_only_commands() {
        if seen.insert(ui.id.clone()) {
            entries.push(serde_json::json!({
                "id": ui.id,
                "title": ui.title,
                "subtitle": ui.subtitle,
                "shortcut": ui.shortcut,
                "enabled": true,
                "group": ui.group,
                "uiOnly": true,
            }));
        }
    }

    for (id, title, subtitle) in DESKTOP_IMAGE_COMMANDS
        .iter()
        .chain(DESKTOP_VAULT_OS_COMMANDS.iter())
    {
        if seen.insert((*id).to_owned()) {
            entries.push(serde_json::json!({
                "id": id,
                "title": title,
                "subtitle": subtitle,
                "shortcut": "",
                "enabled": true,
                "group": "actions",
            }));
        }
    }

    let recent_ids = raw
        .get("recentIds")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    serde_json::json!({
        "commands": entries,
        "recentIds": recent_ids,
    })
}

/// The palette's commands and views of extensions, from `extensions.list`: a command as
/// `ext.<extension>.<name>`, a view as `extview.<extension>.<name>` (docs/EXTENSIONS.md
/// "Commands", "Views"). Only what may run is there: a built-in or an extension of the notebook
/// that is switched on, and approved in the version on disk, or one loaded with `app load`.
pub(super) fn extension_palette_entries(list: &serde_json::Value) -> Vec<serde_json::Value> {
    let text = |v: &serde_json::Value, key: &str| -> String {
        v.get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let items = |v: &serde_json::Value, key: &str| -> Vec<serde_json::Value> {
        v.get(key)
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let entry = |kind: &str, extension: &str, name: &str, title: &str, subtitle: &str| {
        let target = if kind == "ext" { "commandId" } else { "viewId" };
        serde_json::json!({
            "id": format!("{kind}.{extension}.{name}"),
            "title": title,
            "subtitle": subtitle,
            "shortcut": "",
            "enabled": true,
            "group": "extensions",
            "extensionId": extension,
            target: name,
        })
    };
    let mut out = Vec::new();
    for ext in items(list, "extensions") {
        let flag = |key: &str| ext.get(key).and_then(serde_json::Value::as_bool) == Some(true);
        if !flag("builtIn") || !flag("enabled") {
            continue;
        }
        for command in items(&ext, "commands") {
            out.push(entry(
                "ext",
                &text(&ext, "id"),
                &text(&command, "id"),
                &text(&command, "title"),
                &text(&ext, "name"),
            ));
        }
    }
    let overlay = list.get("overlay").unwrap_or(&serde_json::Value::Null);
    for (kind, key, name) in [
        ("ext", "commands", "commandId"),
        ("extview", "destinations", "viewId"),
    ] {
        for item in items(overlay, key) {
            out.push(entry(
                kind,
                &text(&item, "extension"),
                &text(&item, name),
                &text(&item, "label"),
                &text(&item, "extensionTitle"),
            ));
        }
    }
    out
}

pub(super) fn serde_to_variant(v: &serde_json::Value) -> Variant {
    match v {
        serde_json::Value::Null => Variant::Null,
        serde_json::Value::Bool(b) => Variant::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Variant::Int(i)
            } else {
                Variant::Double(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Variant::String(s.clone()),
        serde_json::Value::Array(arr) => Variant::List(arr.iter().map(serde_to_variant).collect()),
        serde_json::Value::Object(map) => {
            let mut out = VariantMap::new();
            for (k, val) in map {
                out.insert(k.clone(), serde_to_variant(val));
            }
            Variant::Map(out)
        }
    }
}

pub(super) fn variant_to_serde(v: &Variant) -> serde_json::Value {
    match v {
        Variant::Null => serde_json::Value::Null,
        Variant::Bool(b) => serde_json::Value::Bool(*b),
        Variant::Int(i) => serde_json::Value::from(*i),
        Variant::Double(d) => serde_json::Value::from(*d),
        Variant::String(s) => serde_json::Value::String(s.clone()),
        Variant::StringList(list) => serde_json::Value::Array(
            list.iter()
                .cloned()
                .map(serde_json::Value::String)
                .collect(),
        ),
        Variant::List(list) => {
            serde_json::Value::Array(list.iter().map(variant_to_serde).collect())
        }
        Variant::Map(map) => {
            let mut obj = serde_json::Map::new();
            for (k, val) in map {
                obj.insert(k.clone(), variant_to_serde(val));
            }
            serde_json::Value::Object(obj)
        }
        Variant::Date(d) => serde_json::Value::String(d.to_string()),
        Variant::DateTime(dt) => serde_json::Value::String(dt.to_string()),
    }
}

pub(super) fn variant_map_to_serde(map: &VariantMap) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    for (k, val) in map {
        obj.insert(k.clone(), variant_to_serde(val));
    }
    serde_json::Value::Object(obj)
}

/// Parses a `theme` `tokens` object into a validated [`ThemeLayer`].
pub fn parse_theme_tokens(tokens: &serde_json::Value) -> Result<ThemeLayer, (String, String)> {
    let Some(obj) = tokens.as_object() else {
        return Err((
            control_error::BAD_PARAMS.to_owned(),
            "theme `tokens` must be an object".to_owned(),
        ));
    };
    let mut map = VariantMap::new();
    for (k, v) in obj {
        map.insert(k.clone(), serde_to_variant(v));
    }
    theme_layer_from(&map).map_err(|why| (control_error::BAD_PARAMS.to_owned(), why))
}

/// The commands or views of an extension as `extensions.list` gives them: `{id, title}`.
pub(super) fn pairs<'a>(of: impl Iterator<Item = (&'a String, &'a String)>) -> serde_json::Value {
    of.map(|(id, title)| serde_json::json!({ "id": id, "title": title }))
        .collect()
}

/// Adds to the answer of `extensions.list` what only the VM knows of each: whether it runs and what
/// is wrong with it, and what the code of a page registered.
pub(super) fn add_what_the_vm_knows(answer: &mut serde_json::Value, known: &[ExtensionRuntimeDto]) {
    let listed = answer
        .get_mut("extensions")
        .and_then(serde_json::Value::as_array_mut);
    for entry in listed.into_iter().flatten() {
        let Some(vm) = known.iter().find(|k| entry["id"] == k.id.as_str()) else {
            continue;
        };
        let kind = match &vm.path {
            _ if vm.live.is_some() => "live",
            _ if vm.builtin => "builtin",
            Some(path) if brulion_util::paths::is_markdown(path) => "page",
            _ => "file",
        };
        entry["title"] = vm.name.as_str().into();
        entry["kind"] = kind.into();
        entry["state"] = vm.state.as_str().into();
        entry["message"] = vm.errors.join("\n").into();
        entry["permissions"] = serde_json::json!(vm.permissions);
        // (What the list knows of a built-in one or a plugin stays: it has descriptions and icons.)
        let of_vm = [
            (
                "commands",
                pairs(vm.commands.iter().map(|c| (&c.id, &c.label))),
            ),
            ("views", pairs(vm.views.iter().map(|v| (&v.id, &v.title)))),
        ];
        for (key, known) in of_vm {
            let listed = entry[key].as_array().is_some_and(|of| !of.is_empty());
            if !listed || vm.live.is_some() {
                entry[key] = known;
            }
        }
        entry["hooks"] = serde_json::json!(vm.hooks);
        if let Some(path) = &vm.path {
            entry["path"] = path.as_str().into();
        }
        if let Some(why) = &vm.reactions_stopped {
            entry["reactionsStopped"] = why.as_str().into();
        }
    }
    // (One that takes the place of a page or of a built-in one is told of in that one's row.)
    let live = answer
        .get_mut("live")
        .and_then(serde_json::Value::as_array_mut);
    for entry in live.into_iter().flatten() {
        let of = |k: &&ExtensionRuntimeDto| k.live.is_some() && entry["id"] == k.id.as_str();
        let Some(vm) = known.iter().find(of) else {
            continue;
        };
        entry["hooks"] = serde_json::json!(vm.hooks);
        if let Some(why) = &vm.reactions_stopped {
            entry["reactionsStopped"] = why.as_str().into();
        }
    }
}

pub(super) fn theme_catalog_json() -> serde_json::Value {
    serde_json::Value::Array(
        theme_tokens()
            .into_iter()
            .map(|tok| {
                let kind = match tok.kind {
                    ThemeTokenKind::Color => "color",
                    ThemeTokenKind::Number => "number",
                    ThemeTokenKind::Font => "font",
                };
                let mut obj = serde_json::Map::new();
                obj.insert("name".to_owned(), serde_json::Value::from(tok.name));
                obj.insert("kind".to_owned(), serde_json::Value::from(kind));
                if tok.kind == ThemeTokenKind::Number {
                    obj.insert("min".to_owned(), serde_json::Value::from(tok.min));
                    obj.insert("max".to_owned(), serde_json::Value::from(tok.max));
                }
                serde_json::Value::Object(obj)
            })
            .collect(),
    )
}

pub(super) fn map_rpc_error(err: RpcError) -> (String, String) {
    let code = match err.code.as_str() {
        "not_found" | "vault_not_found" => control_error::NOT_FOUND,
        "invalid_params" => control_error::BAD_PARAMS,
        "vault_not_open" => control_error::NOT_READY,
        "refused" => control_error::REFUSED,
        "unknown_method" => control_error::UNKNOWN_METHOD,
        "note_locked" => control_error::NOTE_LOCKED,
        "note_encrypted" => control_error::NOTE_ENCRYPTED,
        "conflict" => control_error::CONFLICT,
        _ => control_error::FAILED,
    };
    (code.to_owned(), err.message)
}
