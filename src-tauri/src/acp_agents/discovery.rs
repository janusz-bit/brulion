//! Local ACP agent discovery (built-in catalog, PATH / standard directories, command splitting,
//! and strict Notes MCP server wiring).

use std::collections::HashMap;
use std::env;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use brulion_acp::McpServer;

use super::dto::AcpAgentInfoDto;
use crate::paths::PersistedAcpAgentConfig;

pub(super) struct BuiltinAgentSpec {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    pub(super) default_command: &'static str,
    pub(super) default_args: &'static [&'static str],
    pub(super) probe_binaries: &'static [&'static str],
    /// Bare non-ACP CLI binary name that requires an ACP adapter (e.g. `claude`, `codex`).
    pub(super) bare_cli_binary: Option<&'static str>,
    /// npm package invoked via `npx -y <pkg>` when only `bare_cli_binary` is installed.
    pub(super) npx_adapter_package: Option<&'static str>,
}

pub(super) const BUILTIN_AGENTS: &[BuiltinAgentSpec] = &[
    BuiltinAgentSpec {
        id: "antigravity",
        name: "Antigravity",
        default_command: "agy",
        default_args: &["acp"],
        probe_binaries: &["agy", "antigravity"],
        bare_cli_binary: None,
        npx_adapter_package: None,
    },
    BuiltinAgentSpec {
        id: "claude",
        name: "Claude Code",
        default_command: "claude-agent-acp",
        default_args: &[],
        probe_binaries: &["claude-agent-acp", "claude-code-acp"],
        bare_cli_binary: Some("claude"),
        npx_adapter_package: Some("@agentclientprotocol/claude-agent-acp"),
    },
    BuiltinAgentSpec {
        id: "codex",
        name: "Codex",
        default_command: "codex-acp",
        default_args: &[],
        probe_binaries: &["codex-acp"],
        bare_cli_binary: Some("codex"),
        npx_adapter_package: Some("@agentclientprotocol/codex-acp"),
    },
    BuiltinAgentSpec {
        id: "gemini",
        name: "Gemini CLI",
        default_command: "gemini",
        default_args: &["--acp"],
        probe_binaries: &["gemini"],
        bare_cli_binary: None,
        npx_adapter_package: None,
    },
    BuiltinAgentSpec {
        id: "opencode",
        name: "OpenCode",
        default_command: "opencode",
        default_args: &["acp"],
        probe_binaries: &["opencode"],
        bare_cli_binary: None,
        npx_adapter_package: None,
    },
];

pub(super) fn current_home_dir() -> String {
    env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_default()
}

pub(super) fn current_env_map() -> HashMap<String, String> {
    env::vars().collect()
}

pub(super) fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub(super) fn standard_search_dirs(home: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path_var) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path_var));
    }
    if !home.is_empty() {
        let home_path = PathBuf::from(home);
        for rel in [
            ".antigravity/antigravity/bin",
            ".local/bin",
            ".npm-global/bin",
            ".cargo/bin",
            ".bun/bin",
            ".claude/local",
            "bin",
        ] {
            let candidate = home_path.join(rel);
            if !dirs.contains(&candidate) {
                dirs.push(candidate);
            }
        }
    }
    for sys in [
        "/usr/local/bin",
        "/opt/homebrew/bin",
        "/run/current-system/sw/bin",
    ] {
        let p = PathBuf::from(sys);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}

pub(super) fn find_executable_in_dirs(binary: &str, dirs: &[PathBuf]) -> Option<String> {
    let trimmed = binary.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let direct = Path::new(trimmed);
    if direct.is_absolute() || trimmed.contains('/') || trimmed.contains('\\') {
        return is_executable_file(direct).then(|| direct.to_string_lossy().into_owned());
    }
    for dir in dirs {
        let candidate = dir.join(trimmed);
        if is_executable_file(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
        #[cfg(windows)]
        {
            for ext in [".exe", ".cmd", ".bat"] {
                let win_candidate = dir.join(format!("{trimmed}{ext}"));
                if is_executable_file(&win_candidate) {
                    return Some(win_candidate.to_string_lossy().into_owned());
                }
            }
        }
    }
    None
}

/// Splits a shell-style command string into `[program, args...]` respecting single quotes,
/// double quotes, and platform-appropriate backslash rules without spawning a shell.
pub(super) fn split_acp_command(input: &str) -> Result<Vec<String>, String> {
    split_acp_command_for_platform(input, cfg!(windows))
}

pub(super) fn split_acp_command_for_platform(
    input: &str,
    windows: bool,
) -> Result<Vec<String>, String> {
    if input.contains('\0') {
        return Err("ACP command contains NUL byte".to_owned());
    }
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if in_single {
            if c == '\'' {
                in_single = false;
            } else {
                current.push(c);
            }
        } else if in_double {
            if c == '"' {
                in_double = false;
            } else if c == '\\' {
                if windows {
                    let mut slashes = 1usize;
                    while chars.peek() == Some(&'\\') {
                        chars.next();
                        slashes += 1;
                    }
                    if chars.peek() == Some(&'"') {
                        for _ in 0..(slashes / 2) {
                            current.push('\\');
                        }
                        if slashes % 2 == 1 {
                            chars.next();
                            current.push('"');
                        }
                    } else {
                        for _ in 0..slashes {
                            current.push('\\');
                        }
                    }
                } else {
                    match chars.peek().copied() {
                        Some(next @ ('"' | '\\' | '$' | '`')) => {
                            chars.next();
                            current.push(next);
                        }
                        Some('\n') => {
                            chars.next();
                        }
                        _ => current.push('\\'),
                    }
                }
            } else {
                current.push(c);
            }
        } else {
            match c {
                '\'' => {
                    in_single = true;
                    in_token = true;
                }
                '"' => {
                    in_double = true;
                    in_token = true;
                }
                '\\' if windows => {
                    let mut slashes = 1usize;
                    while chars.peek() == Some(&'\\') {
                        chars.next();
                        slashes += 1;
                    }
                    if chars.peek() == Some(&'"') {
                        for _ in 0..(slashes / 2) {
                            current.push('\\');
                        }
                        if slashes % 2 == 1 {
                            chars.next();
                            current.push('"');
                        }
                    } else {
                        for _ in 0..slashes {
                            current.push('\\');
                        }
                    }
                    in_token = true;
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        if next != '\n' {
                            current.push(next);
                            in_token = true;
                        }
                    } else {
                        current.push('\\');
                        in_token = true;
                    }
                }
                ch if ch.is_whitespace() => {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                other => {
                    current.push(other);
                    in_token = true;
                }
            }
        }
    }

    if in_single || in_double {
        return Err("ACP command contains an unclosed quote".to_owned());
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

pub(super) fn discover_agents_in_dirs(
    dirs: &[PathBuf],
    custom_agents: &[PersistedAcpAgentConfig],
) -> Vec<AcpAgentInfoDto> {
    let mut out = Vec::with_capacity(BUILTIN_AGENTS.len() + custom_agents.len());
    for spec in BUILTIN_AGENTS {
        let mut resolved = None;
        let mut chosen_cmd = spec.default_command.to_owned();
        let mut chosen_args: Vec<String> =
            spec.default_args.iter().map(|s| (*s).to_owned()).collect();
        let mut note: Option<String> = None;

        for bin in spec.probe_binaries {
            if let Some(found) = find_executable_in_dirs(bin, dirs) {
                resolved = Some(found);
                chosen_cmd = (*bin).to_owned();
                break;
            }
        }

        if resolved.is_none()
            && let Some(bare) = spec.bare_cli_binary
            && find_executable_in_dirs(bare, dirs).is_some()
        {
            if let Some(pkg) = spec.npx_adapter_package
                && let Some(npx_path) = find_executable_in_dirs("npx", dirs)
            {
                resolved = Some(npx_path);
                chosen_cmd = "npx".to_owned();
                chosen_args = vec!["-y".to_owned(), pkg.to_owned()];
                note = Some(format!(
                    "Using npx {pkg} ACP adapter (bare '{bare}' CLI detected)"
                ));
            } else {
                note = Some(format!(
                    "Found bare '{bare}' CLI, which does not speak ACP directly; install '{}' or Node.js 'npx'",
                    spec.default_command
                ));
            }
        }

        out.push(AcpAgentInfoDto {
            id: spec.id.to_owned(),
            name: spec.name.to_owned(),
            command: chosen_cmd,
            args: chosen_args,
            installed: resolved.is_some(),
            resolved_path: resolved,
            protocol: "acp".to_owned(),
            note,
        });
    }
    for custom in custom_agents {
        if custom.id.is_empty() || custom.command.is_empty() {
            continue;
        }
        let (prog, mut args, resolved) =
            if let Some(direct) = find_executable_in_dirs(&custom.command, dirs) {
                (
                    custom.command.trim().to_owned(),
                    custom.args.clone(),
                    Some(direct),
                )
            } else {
                let (prog, args) = match split_acp_command(&custom.command) {
                    Ok(mut parts) if !parts.is_empty() => {
                        let prog = parts.remove(0);
                        parts.extend(custom.args.iter().cloned());
                        (prog, parts)
                    }
                    _ => (custom.command.clone(), custom.args.clone()),
                };
                let resolved = find_executable_in_dirs(&prog, dirs);
                (prog, args, resolved)
            };
        if args.is_empty() && !custom.args.is_empty() {
            args.clone_from(&custom.args);
        }
        out.push(AcpAgentInfoDto {
            id: custom.id.clone(),
            name: if custom.name.is_empty() {
                custom.id.clone()
            } else {
                custom.name.clone()
            },
            command: prog,
            args,
            installed: resolved.is_some(),
            resolved_path: resolved,
            protocol: "acp".to_owned(),
            note: None,
        });
    }
    out
}

pub(super) fn validate_custom_agent_id(raw_id: &str) -> Result<String, String> {
    let id = raw_id.trim();
    if id.is_empty() {
        return Err("Custom ACP agent id must not be empty".to_owned());
    }
    if id.len() > 64 {
        return Err("Custom ACP agent id must be 64 characters or fewer".to_owned());
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(
            "Custom ACP agent id may only contain lowercase letters, digits, '-' and '_'"
                .to_owned(),
        );
    }
    if BUILTIN_AGENTS.iter().any(|spec| spec.id == id) {
        return Err(format!("Cannot overwrite built-in ACP agent '{id}'"));
    }
    Ok(id.to_owned())
}

#[cfg(test)]
pub(super) fn build_local_mcp_servers(
    cli_path: Option<&Path>,
    vault_root: Option<&str>,
    notes_access: bool,
) -> Vec<McpServer> {
    build_local_mcp_servers_with_profile(
        cli_path,
        vault_root,
        notes_access,
        None,
        &std::collections::BTreeMap::new(),
    )
}

/// Builds the local `brulion-cli mcp` server specification for an ACP session.
///
/// Security invariant: when `notes_access == false`, returns an empty list — NEVER attaches the
/// vault MCP server and NEVER passes `--preset` or `--toolset` flags.
pub(super) fn build_local_mcp_servers_with_profile(
    cli_path: Option<&Path>,
    vault_root: Option<&str>,
    notes_access: bool,
    preset_id: Option<&str>,
    switched_tools: &std::collections::BTreeMap<String, bool>,
) -> Vec<McpServer> {
    if !notes_access {
        return Vec::new();
    }
    let Some(cli) = cli_path else {
        return Vec::new();
    };
    let Some(vault) = vault_root.map(str::trim).filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let mut args = vec!["mcp".to_owned(), "--vault".to_owned(), vault.to_owned()];
    if let Some(pid) = preset_id.map(str::trim).filter(|s| !s.is_empty())
        && brulion_app_shell::is_valid_preset_id(pid)
    {
        args.push("--preset".to_owned());
        args.push(pid.to_owned());
    }
    for (key, enabled) in switched_tools {
        let trimmed = key.trim();
        if let Some((pid, ts_id)) = brulion_app_shell::parse_toolset_key(trimmed) {
            let pid_valid = brulion_wasm_plugins::is_valid_plugin_id(pid)
                || pid.strip_prefix("wasm:").is_some_and(|rel| {
                    !rel.is_empty()
                        && !rel.contains("..")
                        && !rel.starts_with('/')
                        && !rel.chars().any(char::is_control)
                });
            if pid_valid && brulion_wasm_plugins::is_valid_plugin_id(ts_id) {
                args.push("--toolset".to_owned());
                args.push(format!("{trimmed}={}", if *enabled { "on" } else { "off" }));
            }
        }
    }
    vec![McpServer {
        name: "brulion".to_owned(),
        command: cli.to_string_lossy().into_owned(),
        args,
        env: Vec::new(),
    }]
}

#[cfg(test)]
mod stage4_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn acp_discovery_omits_plugin_mcp_when_notes_access_false_and_passes_valid_flags_when_true() {
        let cli = Path::new("/usr/local/bin/brulion-cli");
        let vault = "/tmp/Notatnik Żółć ąćęłńóśźż";
        let mut switched = BTreeMap::new();
        switched.insert("nawyki:tracker".to_owned(), true);
        switched.insert("silownia:log".to_owned(), false);
        switched.insert("../bad:key".to_owned(), true);

        // Security invariant: notesAccess == false NEVER attaches brulion-cli mcp or flags.
        let isolated = build_local_mcp_servers_with_profile(
            Some(cli),
            Some(vault),
            false,
            Some("researcher"),
            &switched,
        );
        assert!(
            isolated.is_empty(),
            "notes_access=false must never attach MCP server or --preset/--toolset flags"
        );

        // notesAccess == true attaches valid --preset and valid --toolset flags only.
        let attached = build_local_mcp_servers_with_profile(
            Some(cli),
            Some(vault),
            true,
            Some("researcher"),
            &switched,
        );
        assert_eq!(attached.len(), 1);
        assert_eq!(
            attached[0].args,
            vec![
                "mcp",
                "--vault",
                vault,
                "--preset",
                "researcher",
                "--toolset",
                "nawyki:tracker=on",
                "--toolset",
                "silownia:log=off",
            ]
        );

        // Invalid preset IDs (e.g. traversal or whitespace) are ignored safely.
        let bad_preset = build_local_mcp_servers_with_profile(
            Some(cli),
            Some(vault),
            true,
            Some("../evil preset"),
            &BTreeMap::new(),
        );
        assert_eq!(bad_preset[0].args, vec!["mcp", "--vault", vault]);
    }
}
