//! ACP-first thread orchestration workspace, handoff, and agent-resolution helpers.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use brulion_acp::{SCRATCH_PROJECT, is_project_id, project_slug};
use brulion_app_shell::{AgentMessageRole, AgentMode, AgentThread};
use brulion_gitcli::{is_safe_revision, is_valid_branch_name};
use tauri::{AppHandle, Manager, Runtime};

use super::paths::*;
use crate::acp_agents::{AcpAgentInfoDto, AcpSessionInfoDto};
use crate::backend::AppBackend;

pub(super) const AUTO_AGENT_PRIORITY: &[&str] =
    &["claude", "codex", "opencode", "antigravity", "gemini"];
pub(super) const MAX_HANDOFF_CONTEXT_CHARS: usize = 6000;
pub(super) const MAX_HANDOFF_MESSAGE_CHARS: usize = 1200;
pub(super) const NO_INSTALLED_ACP_SETUP_REASON: &str = "No installed ACP agent detected. Install Claude Code, Codex, OpenCode, or Antigravity, add a custom ACP agent, or connect a remote computer.";

pub(super) fn is_scratch_project_label(project: &str) -> bool {
    let trimmed = project.trim();
    trimmed.eq_ignore_ascii_case("scratch")
        || trimmed.eq_ignore_ascii_case("no project")
        || trimmed.eq_ignore_ascii_case("no project (scratch)")
        || trimmed.eq_ignore_ascii_case("bez projektu")
        || trimmed.eq_ignore_ascii_case("bez projektu (scratch)")
        || trimmed.eq_ignore_ascii_case("ohne projekt")
        || trimmed.eq_ignore_ascii_case("ohne projekt (scratch)")
}

/// Converts a thread title or prompt into a clean ASCII branch/folder slug, folding Polish
/// diacritics (`ąćęłńóśźż` → `acelnoszz`) via `brulion_acp::project_slug`.
pub(super) fn slugify_thread_title(raw: &str) -> String {
    let first = first_line_trimmed(raw, 120);
    if !first.chars().any(char::is_alphanumeric) {
        return "thread".to_owned();
    }
    project_slug(&first)
}

/// Validates a user-supplied base branch or git revision before passing it to `git worktree add`,
/// blocking flag injection (`-evil`), NUL/control bytes, traversal (`..`), and invalid ref syntax.
pub(super) fn validate_base_branch_ref(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Base branch must not be empty".to_owned());
    }
    if trimmed.starts_with('-')
        || trimmed.contains('\0')
        || trimmed.contains("..")
        || trimmed.contains("@{")
        || !is_safe_revision(trimmed)
    {
        return Err(format!("Invalid base branch reference '{trimmed}'"));
    }
    if trimmed != "HEAD" && !is_valid_branch_name(trimmed) {
        return Err(format!("Invalid base branch name '{trimmed}'"));
    }
    Ok(trimmed.to_owned())
}

pub(super) fn today_iso_date() -> String {
    let local = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now());
    format!(
        "{:04}-{:02}-{:02}",
        local.year(),
        local.month(),
        local.day()
    )
}

pub(super) fn read_active_vault_path_from_backend<R: Runtime>(
    app: &AppHandle<R>,
) -> Option<String> {
    app.try_state::<Mutex<AppBackend>>().and_then(|state| {
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.active_vault_path().map(str::to_owned)
    })
}

pub(super) fn detect_git_current_branch(dir: &Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if branch.is_empty() || branch == "HEAD" {
        None
    } else {
        Some(branch)
    }
}

pub(super) fn list_local_git_branches(repo_root: &Path) -> HashSet<String> {
    let Ok(out) = std::process::Command::new("git")
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads/"])
        .current_dir(repo_root)
        .output()
    else {
        return HashSet::new();
    };
    if !out.status.success() {
        return HashSet::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Automatically creates an isolated git worktree under `<worktrees_root>/<project_slug>/<slug>`
/// with a free `brulion/<slug>` branch (deduplicated `-2`, `-3`, ...).
pub(super) fn create_auto_worktree_in_root(
    repo_root: &Path,
    worktrees_root: &Path,
    project_id_or_name: &str,
    prompt_or_title: &str,
    base_branch: Option<&str>,
) -> Result<(String, String), String> {
    let validated_base = base_branch
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_base_branch_ref)
        .transpose()?;

    let proj_slug = project_slug(project_id_or_name);
    let base_slug = slugify_thread_title(prompt_or_title);
    let proj_dir = worktrees_root.join(&proj_slug);
    std::fs::create_dir_all(&proj_dir).map_err(|e| {
        format!(
            "Failed to create worktrees directory '{}': {e}",
            proj_dir.display()
        )
    })?;

    let existing_branches = list_local_git_branches(repo_root);
    let mut candidate_slug = base_slug.clone();
    let mut folder = proj_dir.join(&candidate_slug);
    let mut branch = format!("brulion/{candidate_slug}");
    let mut suffix = 2usize;
    while folder.exists() || existing_branches.contains(&branch) || !is_valid_branch_name(&branch) {
        if suffix > 500 {
            return Err("Could not allocate a unique worktree folder and branch name".to_owned());
        }
        candidate_slug = format!("{base_slug}-{suffix}");
        folder = proj_dir.join(&candidate_slug);
        branch = format!("brulion/{candidate_slug}");
        suffix += 1;
    }

    let folder_str = folder.to_string_lossy().into_owned();
    let mut cmd = std::process::Command::new("git");
    cmd.current_dir(repo_root)
        .args(["worktree", "add", "-b", &branch, "--", &folder_str]);
    if let Some(ref base) = validated_base {
        cmd.arg(base);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("Failed to invoke git worktree add: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!("git worktree add failed: {detail}"));
    }
    Ok((folder_str, branch))
}

/// Automatically creates a dedicated scratch folder `<scratch_root>/<date_prefix>-<slug>`
/// (deduplicated `-2`, `-3`, ...).
pub(super) fn create_scratch_dir_in_root(
    scratch_root: &Path,
    date_prefix: &str,
    prompt_or_title: &str,
) -> Result<String, String> {
    std::fs::create_dir_all(scratch_root).map_err(|e| {
        format!(
            "Failed to create scratch root '{}': {e}",
            scratch_root.display()
        )
    })?;
    let base_slug = slugify_thread_title(prompt_or_title);
    let clean_date = date_prefix.trim();
    let base_name = if clean_date.is_empty() {
        base_slug
    } else {
        format!("{clean_date}-{base_slug}")
    };
    let mut candidate = base_name.clone();
    let mut target = scratch_root.join(&candidate);
    let mut suffix = 2usize;
    while target.exists() {
        if suffix > 500 {
            return Err("Could not allocate a unique scratch folder".to_owned());
        }
        candidate = format!("{base_name}-{suffix}");
        target = scratch_root.join(&candidate);
        suffix += 1;
    }
    std::fs::create_dir_all(&target).map_err(|e| {
        format!(
            "Failed to create scratch folder '{}': {e}",
            target.display()
        )
    })?;
    Ok(target.to_string_lossy().into_owned())
}

pub(super) fn truncate_chars_utf8(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

/// Builds a concise, UTF-8-safe handoff summary of recent turns when starting a fresh ACP session
/// on an existing thread (e.g. after switching agents, toggling Notes access, or when resume is
/// unavailable).
pub(super) fn build_handoff_context(thread: &AgentThread) -> Option<String> {
    let non_empty: Vec<_> = thread
        .messages
        .iter()
        .filter(|m| !m.text.trim().is_empty())
        .collect();
    if non_empty.is_empty() {
        return None;
    }
    let header = format!(
        "[Conversation handoff from previous session in thread \"{}\"]\nContinue naturally using this recent conversation context:\n",
        truncate_chars_utf8(thread.title.trim(), 120)
    );
    let budget = MAX_HANDOFF_CONTEXT_CHARS.saturating_sub(header.chars().count());
    let mut entries = Vec::new();
    let mut used = 0usize;
    for msg in non_empty.into_iter().rev() {
        let role = match msg.role {
            AgentMessageRole::User => "USER",
            AgentMessageRole::Assistant => "ASSISTANT",
        };
        let body = truncate_chars_utf8(msg.text.trim(), MAX_HANDOFF_MESSAGE_CHARS);
        let entry = format!("{role}: {body}\n");
        let entry_chars = entry.chars().count();
        if used + entry_chars > budget {
            if entries.is_empty() && budget > 16 {
                entries.push(truncate_chars_utf8(&entry, budget.saturating_sub(1)));
            }
            break;
        }
        used += entry_chars;
        entries.push(entry);
    }
    entries.reverse();
    let mut out = header;
    for entry in entries {
        out.push_str(&entry);
    }
    Some(truncate_chars_utf8(
        out.trim_end(),
        MAX_HANDOFF_CONTEXT_CHARS,
    ))
}

/// Builds a concise, UTF-8-safe delegation briefing from a parent thread (optionally truncated at
/// `from_message_id`) for a delegated child ACP agent thread.
pub(super) fn build_delegation_context(
    parent: &AgentThread,
    from_message_id: Option<&str>,
) -> Option<String> {
    let trimmed_mid = from_message_id.map(str::trim).filter(|s| !s.is_empty());
    let slice = match trimmed_mid.and_then(|mid| parent.messages.iter().position(|m| m.id == mid)) {
        Some(idx) => &parent.messages[..=idx],
        None => &parent.messages[..],
    };
    let header = format!(
        "[Delegated task from parent thread \"{}\" (project: {})]\nYou have been delegated a focused subtask from the parent conversation below:\n",
        truncate_chars_utf8(parent.title.trim(), 120),
        truncate_chars_utf8(parent.project.trim(), 80),
    );
    let non_empty: Vec<_> = slice.iter().filter(|m| !m.text.trim().is_empty()).collect();
    if non_empty.is_empty() {
        return Some(header.trim_end().to_owned());
    }
    let budget = MAX_HANDOFF_CONTEXT_CHARS.saturating_sub(header.chars().count());
    let mut entries = Vec::new();
    let mut used = 0usize;
    for msg in non_empty.into_iter().rev() {
        let role = match msg.role {
            AgentMessageRole::User => "USER",
            AgentMessageRole::Assistant => "ASSISTANT",
        };
        let body = truncate_chars_utf8(msg.text.trim(), MAX_HANDOFF_MESSAGE_CHARS);
        let entry = format!("{role}: {body}\n");
        let entry_chars = entry.chars().count();
        if used + entry_chars > budget {
            if entries.is_empty() && budget > 16 {
                entries.push(truncate_chars_utf8(&entry, budget.saturating_sub(1)));
            }
            break;
        }
        used += entry_chars;
        entries.push(entry);
    }
    entries.reverse();
    let mut out = header;
    for entry in entries {
        out.push_str(&entry);
    }
    Some(truncate_chars_utf8(
        out.trim_end(),
        MAX_HANDOFF_CONTEXT_CHARS,
    ))
}

/// Resolves effective `(mode, notes_access)` for a thread send.
/// - Notes mode defaults `notes_access = true`.
/// - T3Code (`build` / `plan`) mode defaults `notes_access = false` (strict Notes MCP isolation),
///   unless explicitly enabled (`notes_access = Some(true)` or saved on the thread).
pub(super) fn resolve_effective_mode_and_notes_access(
    explicit_mode: Option<&str>,
    explicit_notes_access: Option<bool>,
    explicit_project: Option<&str>,
    saved: Option<&AgentThread>,
) -> (&'static str, bool) {
    let project_for_mode = explicit_project
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            saved
                .map(|t| t.project.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("");

    let effective_mode = explicit_mode
        .map(str::trim)
        .and_then(|m| {
            if m.eq_ignore_ascii_case("notes") {
                Some("notes")
            } else if m.eq_ignore_ascii_case("plan") {
                Some("plan")
            } else if m.eq_ignore_ascii_case("build") {
                Some("build")
            } else {
                None
            }
        })
        .or_else(|| {
            saved.map(|t| match t.mode {
                AgentMode::Notes => "notes",
                AgentMode::Plan => "plan",
                AgentMode::Build => "build",
            })
        })
        .unwrap_or_else(|| {
            if is_notes_project_label(project_for_mode) {
                "notes"
            } else {
                "build"
            }
        });

    let effective_notes_access = explicit_notes_access
        .or_else(|| saved.and_then(|t| t.notes_access))
        .unwrap_or(effective_mode == "notes");

    (effective_mode, effective_notes_access)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedAgentChoice {
    pub(super) agent_id: String,
    pub(super) agent_name: String,
    /// `true` when explicitly selected by `agent_id` or an ACP-matching `model` hint.
    pub(super) explicit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AgentResolutionOutcome {
    Selected(ResolvedAgentChoice),
    NeedsSetup(String),
    NoneAvailable,
}

pub(super) fn find_discovered_agent<'a>(
    discovered: &'a [AcpAgentInfoDto],
    query: &str,
) -> Option<&'a AcpAgentInfoDto> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bare = trimmed.strip_prefix("acp:").unwrap_or(trimmed).trim();
    if bare.is_empty() {
        return None;
    }
    discovered.iter().find(|a| {
        a.id.eq_ignore_ascii_case(bare)
            || a.name.eq_ignore_ascii_case(bare)
            || a.name.eq_ignore_ascii_case(trimmed)
    })
}

/// Resolves the target ACP agent according to orchestrator priority:
/// explicit `agent_id` -> `model` matching a discovered ACP agent (stripping `acp:`) ->
/// saved thread's `acp_agent_id` -> auto-select in priority order
/// `["claude", "codex", "opencode", "antigravity", "gemini"]`, then any other installed custom agent.
pub(super) fn resolve_target_acp_agent(
    discovered: &[AcpAgentInfoDto],
    explicit_agent_id: Option<&str>,
    model_hint: Option<&str>,
    saved_agent_id: Option<&str>,
    target_device_id: Option<&str>,
    allow_auto_select: bool,
) -> AgentResolutionOutcome {
    let is_remote = target_device_id
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());

    // 1. Explicit agent_id.
    if let Some(raw_id) = explicit_agent_id.map(str::trim).filter(|s| !s.is_empty()) {
        let bare = raw_id.strip_prefix("acp:").unwrap_or(raw_id).trim();
        if is_remote {
            let name = find_discovered_agent(discovered, bare)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| bare.to_owned());
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: bare.to_owned(),
                agent_name: name,
                explicit: true,
            });
        }
        if let Some(found) = find_discovered_agent(discovered, bare) {
            if found.installed {
                return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                    agent_id: found.id.clone(),
                    agent_name: found.name.clone(),
                    explicit: true,
                });
            }
            return AgentResolutionOutcome::NeedsSetup(format!(
                "ACP agent '{}' ({}) is not installed on PATH. Install it, choose another installed ACP agent, or connect a remote computer.",
                found.name, found.command
            ));
        }
        return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
            agent_id: bare.to_owned(),
            agent_name: bare.to_owned(),
            explicit: true,
        });
    }

    // 2. Match model hint against discovered ACP agent ids/names (strip `acp:` prefix).
    if let Some(raw_model) = model_hint.map(str::trim).filter(|s| !s.is_empty()) {
        let bare = raw_model.strip_prefix("acp:").unwrap_or(raw_model).trim();
        if let Some(found) = find_discovered_agent(discovered, bare)
            && (found.installed || is_remote)
        {
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: found.id.clone(),
                agent_name: found.name.clone(),
                explicit: true,
            });
        }
        if is_remote && raw_model.starts_with("acp:") && !bare.is_empty() {
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: bare.to_owned(),
                agent_name: bare.to_owned(),
                explicit: true,
            });
        }
    }

    // 3. Saved thread's persisted `acp_agent_id`.
    if let Some(saved_id) = saved_agent_id.map(str::trim).filter(|s| !s.is_empty()) {
        let bare = saved_id.strip_prefix("acp:").unwrap_or(saved_id).trim();
        if is_remote {
            let name = find_discovered_agent(discovered, bare)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| bare.to_owned());
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: bare.to_owned(),
                agent_name: name,
                explicit: false,
            });
        }
        if let Some(found) = find_discovered_agent(discovered, bare)
            && found.installed
        {
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: found.id.clone(),
                agent_name: found.name.clone(),
                explicit: false,
            });
        }
    }

    // 4. Auto-select when permitted.
    if !allow_auto_select {
        return AgentResolutionOutcome::NoneAvailable;
    }
    if is_remote {
        return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
            agent_id: String::new(),
            agent_name: "ACP".to_owned(),
            explicit: false,
        });
    }
    for prio in AUTO_AGENT_PRIORITY {
        if let Some(found) = discovered
            .iter()
            .find(|a| a.id.eq_ignore_ascii_case(prio) && a.installed)
        {
            return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
                agent_id: found.id.clone(),
                agent_name: found.name.clone(),
                explicit: false,
            });
        }
    }
    if let Some(custom) = discovered.iter().find(|a| a.installed) {
        return AgentResolutionOutcome::Selected(ResolvedAgentChoice {
            agent_id: custom.id.clone(),
            agent_name: custom.name.clone(),
            explicit: false,
        });
    }
    AgentResolutionOutcome::NeedsSetup(NO_INSTALLED_ACP_SETUP_REASON.to_owned())
}

/// Checks whether an existing live ACP session's Notes MCP access conflicts with `desired`.
/// Always flags a mismatch when the live session actually has Notes MCP attached while `desired`
/// is `false` (strict isolation).
pub(super) fn session_notes_mismatch(
    actual_session_notes: bool,
    link_requested_notes: Option<bool>,
    desired_notes_access: bool,
) -> bool {
    let effective = link_requested_notes.unwrap_or(actual_session_notes);
    effective != desired_notes_access || (actual_session_notes && !desired_notes_access)
}

/// Resolved execution workspace for a new or restarted ACP session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedThreadWorkspace {
    pub(super) working_dir: String,
    pub(super) worktree_path: Option<String>,
    pub(super) branch: Option<String>,
    pub(super) env_mode: String,
    pub(super) project_slug: String,
    pub(super) project_label: Option<String>,
    /// Newly created git worktree `(repo_root, worktree_dir, branch)` that must be rolled back
    /// if session startup or thread persistence fails.
    pub(super) created_worktree: Option<(String, String, String)>,
    /// Newly created scratch directory that must be rolled back on startup/persistence failure.
    pub(super) created_scratch_dir: Option<String>,
}

/// Removes a newly created git worktree (and its newly allocated branch) or scratch folder when
/// session startup or thread persistence fails. Never touches reused existing workspaces.
pub(super) fn cleanup_created_workspace(workspace: &ResolvedThreadWorkspace) {
    if let Some((repo_root, wt_dir, branch)) = &workspace.created_worktree {
        let _ = std::process::Command::new("git")
            .current_dir(repo_root)
            .args(["worktree", "remove", "--force", "--", wt_dir])
            .output();
        if Path::new(wt_dir).exists() {
            let _ = std::fs::remove_dir_all(wt_dir);
            let _ = std::process::Command::new("git")
                .current_dir(repo_root)
                .args(["worktree", "prune"])
                .output();
        }
        if !branch.trim().is_empty() {
            let _ = std::process::Command::new("git")
                .current_dir(repo_root)
                .args(["branch", "-D", "--", branch])
                .output();
        }
    }
    if let Some(scratch_dir) = &workspace.created_scratch_dir {
        let _ = std::fs::remove_dir_all(scratch_dir);
    }
}

/// Extracts current string and boolean ACP session options from `session_info` so they can be
/// re-applied across a session restart (e.g. toggling `notes_access`).
pub(super) fn extract_initial_config_from_session_info(
    info: Option<&AcpSessionInfoDto>,
) -> (BTreeMap<String, String>, BTreeMap<String, bool>) {
    let mut str_cfg = BTreeMap::new();
    let mut bool_cfg = BTreeMap::new();
    let Some(info) = info else {
        return (str_cfg, bool_cfg);
    };
    for opt in &info.options {
        let id = opt.id.trim();
        if id.is_empty() {
            continue;
        }
        if opt.boolean {
            if let Some(b) = opt.current_value.as_bool() {
                bool_cfg.insert(id.to_owned(), b);
            } else if let Some(s) = opt.current_value.as_str() {
                let low = s.trim().to_ascii_lowercase();
                if low == "true" {
                    bool_cfg.insert(id.to_owned(), true);
                } else if low == "false" {
                    bool_cfg.insert(id.to_owned(), false);
                }
            }
        } else if let Some(s) = opt.current_value.as_str() {
            let val = s.trim();
            if !val.is_empty() {
                str_cfg.insert(id.to_owned(), val.to_owned());
            }
        } else if let Some(n) = opt.current_value.as_i64() {
            str_cfg.insert(id.to_owned(), n.to_string());
        } else if let Some(n) = opt.current_value.as_u64() {
            str_cfg.insert(id.to_owned(), n.to_string());
        }
    }
    (str_cfg, bool_cfg)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_thread_workspace_in_roots(
    saved: Option<&AgentThread>,
    project_input: &str,
    resolved_code_proj: Option<(&str, &str, &str)>,
    requested_env_mode: Option<&str>,
    base_branch: Option<&str>,
    prompt_or_title: &str,
    target_device_id: Option<&str>,
    effective_mode: &str,
    active_vault_path: Option<&str>,
    worktrees_root: &Path,
    scratch_root: &Path,
    date_prefix: &str,
) -> Result<ResolvedThreadWorkspace, String> {
    let is_remote = target_device_id
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let req_env = requested_env_mode
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            saved
                .and_then(|t| t.env_mode.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    let is_scratch = req_env.is_some_and(|e| e.eq_ignore_ascii_case("scratch"))
        || is_scratch_project_label(project_input);

    if is_remote {
        let env_mode = req_env.map(str::to_ascii_lowercase).unwrap_or_else(|| {
            if is_scratch {
                "scratch".to_owned()
            } else if effective_mode == "notes" {
                "notes".to_owned()
            } else {
                "local".to_owned()
            }
        });
        let proj_trimmed = project_input.trim();
        let (remote_project_slug, proj_label) = if is_scratch {
            (SCRATCH_PROJECT.to_owned(), Some("scratch".to_owned()))
        } else if is_notes_project_label(proj_trimmed) {
            (String::new(), None)
        } else if let Some((slug, name, _)) = resolved_code_proj {
            (slug.to_owned(), Some(name.to_owned()))
        } else {
            let slug = if is_project_id(proj_trimmed) {
                proj_trimmed.to_owned()
            } else {
                project_slug(proj_trimmed)
            };
            (slug, Some(proj_trimmed.to_owned()))
        };
        let remote_worktree = saved
            .and_then(|t| t.worktree_path.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let remote_branch = base_branch
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| saved.and_then(|t| t.branch.clone()));
        return Ok(ResolvedThreadWorkspace {
            working_dir: remote_worktree.clone().unwrap_or_default(),
            worktree_path: remote_worktree,
            branch: remote_branch,
            env_mode,
            project_slug: remote_project_slug,
            project_label: proj_label,
            created_worktree: None,
            created_scratch_dir: None,
        });
    }

    // 1. Reuse an existing saved worktree/scratch folder if it still exists on disk.
    if let Some(existing_wt) = saved
        .and_then(|t| t.worktree_path.as_deref())
        .map(str::trim)
        .filter(|p| !p.is_empty() && Path::new(p).is_dir())
    {
        let branch = saved
            .and_then(|t| t.branch.clone())
            .filter(|b| !b.trim().is_empty())
            .or_else(|| detect_git_current_branch(Path::new(existing_wt)));
        let env_mode = req_env.map(str::to_ascii_lowercase).unwrap_or_else(|| {
            if is_scratch {
                "scratch".to_owned()
            } else {
                "worktree".to_owned()
            }
        });
        let (proj_slug, proj_label) = match resolved_code_proj {
            Some((slug, name, _)) => (slug.to_owned(), Some(name.to_owned())),
            None => (
                if is_scratch {
                    "scratch".to_owned()
                } else {
                    String::new()
                },
                (!project_input.trim().is_empty()).then(|| project_input.trim().to_owned()),
            ),
        };
        return Ok(ResolvedThreadWorkspace {
            working_dir: existing_wt.to_owned(),
            worktree_path: Some(existing_wt.to_owned()),
            branch,
            env_mode,
            project_slug: proj_slug,
            project_label: proj_label,
            created_worktree: None,
            created_scratch_dir: None,
        });
    }

    // 2. Scratch folder mode (`env_mode == "scratch"` or project is `"scratch"` / `"No project"`).
    if is_scratch {
        let scratch_dir = create_scratch_dir_in_root(scratch_root, date_prefix, prompt_or_title)?;
        return Ok(ResolvedThreadWorkspace {
            working_dir: scratch_dir.clone(),
            worktree_path: Some(scratch_dir.clone()),
            branch: None,
            env_mode: "scratch".to_owned(),
            project_slug: "scratch".to_owned(),
            project_label: Some("scratch".to_owned()),
            created_worktree: None,
            created_scratch_dir: Some(scratch_dir),
        });
    }

    // 3. Registered local Code project (worktree or local root).
    if let Some((proj_slug, proj_name, proj_path)) = resolved_code_proj {
        if req_env.is_some_and(|e| e.eq_ignore_ascii_case("worktree")) {
            let (wt_folder, wt_branch) = create_auto_worktree_in_root(
                Path::new(proj_path),
                worktrees_root,
                proj_slug,
                prompt_or_title,
                base_branch,
            )?;
            return Ok(ResolvedThreadWorkspace {
                working_dir: wt_folder.clone(),
                worktree_path: Some(wt_folder.clone()),
                branch: Some(wt_branch.clone()),
                env_mode: "worktree".to_owned(),
                project_slug: proj_slug.to_owned(),
                project_label: Some(proj_name.to_owned()),
                created_worktree: Some((proj_path.to_owned(), wt_folder, wt_branch)),
                created_scratch_dir: None,
            });
        }
        let branch = detect_git_current_branch(Path::new(proj_path));
        return Ok(ResolvedThreadWorkspace {
            working_dir: proj_path.to_owned(),
            worktree_path: None,
            branch,
            env_mode: "local".to_owned(),
            project_slug: proj_slug.to_owned(),
            project_label: Some(proj_name.to_owned()),
            created_worktree: None,
            created_scratch_dir: None,
        });
    }

    // 4. Notes mode (active vault directory, falling back to current working directory).
    let vault_cwd = active_vault_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .map(|p| p.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| ".".to_owned());

    Ok(ResolvedThreadWorkspace {
        working_dir: vault_cwd,
        worktree_path: None,
        branch: None,
        env_mode: "notes".to_owned(),
        project_slug: String::new(),
        project_label: None,
        created_worktree: None,
        created_scratch_dir: None,
    })
}
