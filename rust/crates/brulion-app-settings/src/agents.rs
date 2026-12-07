//! ACP AI agent configuration structs and presets (`src/app/shell/workspaceagents.h`, `.cpp`).

use brulion_qtjson::{Object as JsonObject, Value as JsonValue};

/// An AI agent configured on this device (`AppSettings::acpAgents`).
#[derive(Debug, Clone, PartialEq)]
pub struct AgentConfig {
    /// Stable id used in `partner: acp:<id>`: lowercase ASCII letters, digits, and `-`.
    pub id: String,
    /// Display name shown in chat and settings.
    pub name: String,
    /// Program and arguments, as a shell would split them (local agents).
    pub command: String,
    /// Whether the session gets Brulion's MCP server tools.
    pub tools: bool,
    /// Remembered session options (`{option id -> value}`).
    pub options: JsonObject,
    /// Options offered by the last session (`acp::ConfigOption::toJson()`).
    pub known: Vec<JsonValue>,
    /// Remote agent URL (`""` for a local program on this device).
    pub url: String,
    /// Agent id on the remote computer.
    pub remote: String,
    /// Display name of the remote computer.
    pub host: String,
    /// Notebook folder path on the remote computer.
    pub root: String,
    /// Pairing token (kept in `<app data>/secrets/acp-<id>`, never in settings).
    pub token: String,
    /// "Let it change the app while it runs" (`--app-control`).
    pub app_access: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            command: String::new(),
            tools: true,
            options: JsonObject::new(),
            known: Vec::new(),
            url: String::new(),
            remote: String::new(),
            host: String::new(),
            root: String::new(),
            token: String::new(),
            app_access: false,
        }
    }
}

impl AgentConfig {
    pub fn is_remote(&self) -> bool {
        !self.url.is_empty()
    }

    /// Whether two configs run the same underlying program (name and remembered options may differ).
    pub fn same_program(&self, other: &Self) -> bool {
        self.id == other.id
            && self.command == other.command
            && self.tools == other.tools
            && self.url == other.url
            && self.remote == other.remote
            && self.token == other.token
            && self.app_access == other.app_access
    }
}

/// Summary row shown in Settings → AI → AI agents (`AppSettings::acpAgentRows`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRow {
    pub id: String,
    pub name: String,
    pub command: String,
    pub tools: bool,
    pub app: bool,
    pub remote: bool,
    pub host: String,
    pub summary: String,
}

/// Preset offered in the "Add agent" menu (`AppSettings::acpPresets`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentPreset {
    pub id: String,
    pub name: String,
    pub command: String,
}

/// Built-in agent presets (`WorkspaceAgents::presets`).
pub fn default_presets() -> Vec<AgentConfig> {
    vec![
        AgentConfig {
            id: "claude".into(),
            name: "Claude Code".into(),
            command: "npx -y @agentclientprotocol/claude-agent-acp".into(),
            ..AgentConfig::default()
        },
        AgentConfig {
            id: "codex".into(),
            name: "Codex".into(),
            command: "npx -y @agentclientprotocol/codex-acp".into(),
            ..AgentConfig::default()
        },
        AgentConfig {
            id: "gemini".into(),
            name: "Gemini CLI".into(),
            command: "npx -y @google/gemini-cli --acp".into(),
            ..AgentConfig::default()
        },
        AgentConfig {
            id: "opencode".into(),
            name: "OpenCode".into(),
            command: "npx -y opencode-ai acp".into(),
            ..AgentConfig::default()
        },
    ]
}
