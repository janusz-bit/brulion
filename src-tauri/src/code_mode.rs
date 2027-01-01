//! Native Code Mode backend for the Tauri v2 shell (desktop + Android):
//!
//! * Persistent local project registry stored in `shell-state.json` (`0o600` on Unix).
//! * Local Git repository inspection and mutations parsed through `brulion-gitcli` (status,
//!   unified diffs and hunks, staging/unstaging, discarding, commits, branches, worktrees, and
//!   stash checkpoints).
//! * Workspace file indexing, fuzzy `@file` mention search, and bounded UTF-8 file reading through
//!   `brulion-codefiles`.
//! * Project-scoped integrated terminal command runner decoded safely through
//!   `brulion_term::Terminal` (never emitting raw ANSI HTML).
//!
//! Security and cross-platform invariants:
//! * Zero unsafe code (`#![forbid(unsafe_code)]`) and compiles cleanly on both
//!   `x86_64-unknown-linux-gnu` and `aarch64-linux-android`.
//! * All Git invocations run `git` directly via `std::process::Command::new("git")` with
//!   `--literal-pathspecs`, explicit argument arrays, `--` path separators, and
//!   `GIT_TERMINAL_PROMPT=0` (never through `sh -c`).
//! * Every file read and Git path is lexically validated and canonicalized to stay strictly inside
//!   the registered project root directory.

#![forbid(unsafe_code)]

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use brulion_codefiles::{
    DirEntry, FileIndex, FileKind, FileStat, Kinds, ViewerFs, WalkFs, clean_relative_path,
    language_for_path, mentioned_paths, read_for_viewer, skipped_folder,
};
use brulion_gitcli::{
    Change, EntryKind, FilePatch, StatusEntry, branch_format, change_letter, change_name,
    change_of, change_of_raw_status, is_safe_relative_path, is_valid_branch_name, log_format,
    looks_binary, parse_branches, parse_log, parse_patch, parse_patch_preview, parse_stashes,
    parse_status, parse_worktrees, stash_format, subject_of,
};
use brulion_term::{Terminal, logical_line};
use brulion_webhook::new_token;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::paths::{
    MAX_CODE_PROJECTS, PersistedCodeModeState, PersistedCodeProject, canonical_path_eq_or_inside,
    canonical_path_strictly_inside, canonical_strip_prefix, canonicalize_clean,
    load_code_mode_state, normalize_root_str, sanitize_windows_corrupted_verbatim_input,
    save_code_mode_state,
};

/// Maximum bytes read when previewing diffs or untracked files (256 KiB).
const MAX_DIFF_PREVIEW_BYTES: usize = 256 * 1024;

/// Maximum bytes read for a UTF-8 source file preview (512 KiB).
const MAX_FILE_READ_BYTES: usize = 512 * 1024;

/// Maximum combined stdout + stderr bytes captured from a terminal command (512 KiB).
const MAX_TERMINAL_OUTPUT_BYTES: usize = 512 * 1024;

/// Wall-clock timeout for a single terminal command execution.
const TERMINAL_TIMEOUT: Duration = Duration::from_secs(30);

/// Wall-clock timeout for a single local Git CLI command.
const GIT_COMMAND_TIMEOUT: Duration = Duration::from_secs(20);

/// Poll interval while waiting for a child process with a timeout.
const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(15);

/// Default number of files returned by `code_files_list`.
const DEFAULT_FILES_LIMIT: usize = 200;

/// Hard upper bound on files returned by `code_files_list`.
const MAX_FILES_LIMIT: usize = 2_000;

/// Hard upper bound on entries walked into a `brulion_codefiles::FileIndex`.
const MAX_WALK_INDEX_ENTRIES: usize = 20_000;

/// Most bytes read of `git ls-files`.
const MAX_FILE_LIST_BYTES: usize = 2 * 1024 * 1024;

/// How long a project's file index answers the searches after the one it was built for.
const INDEX_KEPT_FOR: Duration = Duration::from_secs(5);

/// Default virtual terminal width fed into `brulion_term::Terminal`.
const DEFAULT_TERM_COLS: u16 = 120;

/// Default virtual terminal height fed into `brulion_term::Terminal`.
const DEFAULT_TERM_ROWS: u16 = 40;

/// Scrollback capacity for decoding command output through `brulion_term::Terminal`.
const TERM_SCROLLBACK_LIMIT: i32 = 4_000;

/// Maximum number of recent commits returned in `code_git_status`.
const MAX_COMMIT_LOG: usize = 30;

/// Maximum length of a terminal command string in characters.
const MAX_TERMINAL_COMMAND_CHARS: usize = 8_192;

/// Maximum length of a Git commit message in characters.
const MAX_COMMIT_MESSAGE_CHARS: usize = 8_192;

/// Maximum length of a Git checkpoint label in characters.
const MAX_CHECKPOINT_LABEL_CHARS: usize = 200;

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

/// Simple `{ ok: boolean }` acknowledgment DTO.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeOkDto {
    pub ok: bool,
}

/// Registered local Code Mode project with live Git metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeProjectDto {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub added_at: String,
    pub is_git_repo: bool,
    pub current_branch: String,
    pub dirty_count: usize,
}

/// One changed file entry in `code_git_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFileEntryDto {
    pub path: String,
    pub old_path: String,
    pub status: String,
    pub letter: String,
    pub staged_code: String,
    pub unstaged_code: String,
}

/// One Git branch entry parsed via `brulion_gitcli::parse_branches`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchDto {
    pub name: String,
    pub current: bool,
    pub remote: bool,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub oid: String,
}

/// One Git worktree entry parsed via `brulion_gitcli::parse_worktrees`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorktreeDto {
    pub path: String,
    pub branch: String,
    pub head: String,
    pub bare: bool,
    pub detached: bool,
    pub locked: bool,
}

/// One recent Git commit parsed via `brulion_gitcli::parse_log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitDto {
    pub oid: String,
    pub short_oid: String,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub subject: String,
}

/// Full repository status snapshot returned by `code_git_status` and `code_git_stage`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusDto {
    pub is_git_repo: bool,
    pub branch: String,
    pub detached: bool,
    pub initial: bool,
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub staged: Vec<GitFileEntryDto>,
    pub unstaged: Vec<GitFileEntryDto>,
    pub untracked: Vec<GitFileEntryDto>,
    pub branches: Vec<GitBranchDto>,
    pub worktrees: Vec<GitWorktreeDto>,
    pub recent_commits: Vec<GitCommitDto>,
}

/// Single line inside a unified diff hunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLineDto {
    pub kind: String,
    pub prefix: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_line: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_line: Option<i32>,
}

/// Single hunk parsed via `brulion_gitcli::parse_patch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunkDto {
    pub header: String,
    pub old_start: i32,
    pub old_lines: i32,
    pub new_start: i32,
    pub new_lines: i32,
    pub section: String,
    pub lines: Vec<DiffLineDto>,
}

/// Unified diff result returned by `code_git_diff`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffDto {
    pub file_path: String,
    pub staged: bool,
    pub is_binary: bool,
    #[serde(default)]
    pub truncated: bool,
    pub hunks: Vec<DiffHunkDto>,
    pub raw_diff: String,
}

/// Result returned by `code_git_commit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitResultDto {
    pub ok: bool,
    pub commit_sha: String,
    pub summary: String,
}

/// Result returned by `code_git_switch_branch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchSwitchResultDto {
    pub ok: bool,
    pub branch: String,
}

/// One Git stash checkpoint parsed via `brulion_gitcli::parse_stashes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointDto {
    pub stash_ref: String,
    pub index: u32,
    pub oid: String,
    pub time: i64,
    pub branch: String,
    pub message: String,
}

/// Result returned by `code_git_checkpoint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckpointResultDto {
    pub ok: bool,
    pub checkpoints: Vec<GitCheckpointDto>,
    pub message: String,
}

/// One file hit returned by `code_files_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeFileEntryDto {
    pub path: String,
    pub name: String,
    pub language: String,
    pub score: i32,
    pub size_bytes: u64,
    /// A folder (only when folders were asked for); its `path` has no trailing "/".
    pub is_folder: bool,
}

/// File listing and `@file` fuzzy autocomplete response returned by `code_files_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeFilesListDto {
    pub files: Vec<CodeFileEntryDto>,
    pub total_count: usize,
    pub truncated: bool,
}

/// UTF-8 file preview returned by `code_file_read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeFileContentDto {
    pub relative_path: String,
    pub content: String,
    pub line_count: usize,
    pub language: String,
    pub truncated: bool,
}

/// Command execution output decoded via `brulion_term::Terminal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeTerminalExecDto {
    pub exit_code: i32,
    pub output_lines: Vec<String>,
    pub cwd: String,
    pub duration_ms: u64,
    pub truncated: bool,
}

// ---------------------------------------------------------------------------
// Managed State & Persistence
// ---------------------------------------------------------------------------

/// Persisted Code Mode project registry state held in memory and mirrored to `shell-state.json`.
#[derive(Debug, Default)]
pub struct CodeModeState {
    state_path: Option<PathBuf>,
    persisted: PersistedCodeModeState,
}

impl CodeModeState {
    pub fn with_state_path(state_path: Option<PathBuf>) -> Self {
        let persisted = state_path
            .as_deref()
            .map(load_code_mode_state)
            .unwrap_or_default();
        Self {
            state_path,
            persisted,
        }
    }

    fn save(&self) -> Result<(), String> {
        let Some(path) = self.state_path.as_deref() else {
            return Ok(());
        };
        save_code_mode_state(path, &self.persisted)
    }

    /// Returns a cloned snapshot of persisted project records.
    pub fn projects_snapshot(&self) -> Vec<PersistedCodeProject> {
        self.persisted.code_projects.clone()
    }

    /// Resolves and canonicalizes a registered project directory, ensuring it still exists.
    pub fn resolve_project_root(&self, project_id: &str) -> Result<PathBuf, String> {
        let trimmed = project_id.trim();
        if trimmed.is_empty() {
            return Err("EINVAL: projectId must not be empty".to_owned());
        }
        let project = self
            .persisted
            .code_projects
            .iter()
            .find(|p| p.id == trimmed)
            .ok_or_else(|| format!("ENOENT: unknown code project: {trimmed}"))?;
        canonicalize_existing_dir(&project.root_path)
    }

    /// Validates and registers a local folder as a Code Mode project.
    pub fn add_project(
        &mut self,
        root_path: &str,
        custom_name: Option<&str>,
    ) -> Result<PersistedCodeProject, String> {
        let canonical = canonicalize_existing_dir(root_path)?;
        let normalized_root = normalize_root_str(&canonical.to_string_lossy());
        if normalized_root.is_empty() {
            return Err("EINVAL: project root path must not be empty".to_owned());
        }

        let explicit_name = custom_name.map(str::trim).filter(|s| !s.is_empty());

        if let Some(existing) = self
            .persisted
            .code_projects
            .iter_mut()
            .find(|p| p.root_path == normalized_root)
        {
            if let Some(name) = explicit_name {
                existing.name = name.to_owned();
                let updated = existing.clone();
                self.save()?;
                return Ok(updated);
            }
            return Ok(existing.clone());
        }

        if self.persisted.code_projects.len() >= MAX_CODE_PROJECTS {
            return Err(format!(
                "ENOSPC: maximum of {MAX_CODE_PROJECTS} registered code projects reached"
            ));
        }

        let derived_name = explicit_name
            .map(str::to_owned)
            .or_else(|| {
                canonical
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| normalized_root.clone());

        let record = PersistedCodeProject {
            id: generate_project_id(),
            name: derived_name,
            root_path: normalized_root,
            added_at: current_local_stamp(),
        };
        self.persisted.code_projects.push(record.clone());
        self.persisted.normalize();
        self.save()?;
        Ok(record)
    }

    /// Removes a project from the persisted registry without touching any files on disk.
    pub fn remove_project(&mut self, project_id: &str) -> Result<bool, String> {
        let trimmed = project_id.trim();
        let before = self.persisted.code_projects.len();
        self.persisted.code_projects.retain(|p| p.id != trimmed);
        let removed = self.persisted.code_projects.len() != before;
        if removed {
            self.save()?;
        }
        Ok(removed)
    }
}

/// Shared Tauri managed runtime handle for Code Mode commands.
#[derive(Debug, Default)]
pub struct CodeModeRuntime {
    inner: Arc<Mutex<CodeModeState>>,
}

impl CodeModeRuntime {
    pub fn with_state_path(state_path: Option<PathBuf>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CodeModeState::with_state_path(state_path))),
        }
    }

    /// Builds the runtime from an already loaded section (`crate::paths::StartupShellState`).
    pub fn from_persisted(state_path: Option<PathBuf>, persisted: PersistedCodeModeState) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CodeModeState {
                state_path,
                persisted,
            })),
        }
    }

    pub fn state_arc(&self) -> Arc<Mutex<CodeModeState>> {
        Arc::clone(&self.inner)
    }

    /// Returns registered local projects mapped to `brulion-acp::HostProject` entries with unique
    /// valid slugs (`project_slug`), suitable for `brulion-cli acp serve --projects`.
    pub fn host_projects(&self) -> Vec<brulion_acp::HostProject> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut used_ids: Vec<String> = Vec::new();
        let mut out = Vec::new();
        for p in &guard.persisted.code_projects {
            let trimmed_root = p.root_path.trim();
            if trimmed_root.is_empty() || !Path::new(trimmed_root).is_absolute() {
                continue;
            }
            let base = brulion_acp::project_slug(&p.name);
            let mut slug = base.clone();
            let mut suffix = 2usize;
            while used_ids.contains(&slug) {
                slug = format!("{base}-{suffix}");
                suffix += 1;
            }
            used_ids.push(slug.clone());
            out.push(brulion_acp::HostProject {
                id: slug,
                name: p.name.clone(),
                path: trimmed_root.to_owned(),
                worktrees_root: String::new(),
            });
        }
        out
    }

    /// Resolves a host project slug OR local project ID OR project name to `(project_name, root_path)`.
    pub fn find_project_by_slug_or_id(&self, query: &str) -> Option<(String, String)> {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        for hp in self.host_projects() {
            if hp.id == q || hp.name.eq_ignore_ascii_case(q) {
                return Some((hp.name, hp.path));
            }
        }
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .persisted
            .code_projects
            .iter()
            .find(|p| p.id == q || p.name.eq_ignore_ascii_case(q))
            .map(|p| (p.name.clone(), p.root_path.clone()))
    }
}

// ---------------------------------------------------------------------------
// Validation & Process Helpers
// ---------------------------------------------------------------------------

fn generate_project_id() -> String {
    let suffix: String = new_token().chars().take(12).collect();
    format!("proj_{suffix}")
}

fn current_local_stamp() -> String {
    let local = TimeZone::system().to_datetime(Timestamp::now());
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.year(),
        local.month(),
        local.day(),
        local.hour(),
        local.minute()
    )
}

fn canonicalize_existing_dir(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("EINVAL: project path must not be empty".to_owned());
    }
    if trimmed.contains('\0') {
        return Err("EINVAL: project path contains a NUL byte".to_owned());
    }
    let sanitized = sanitize_windows_corrupted_verbatim_input(trimmed);
    let path = Path::new(sanitized.as_ref());
    let canonical = canonicalize_clean(path)
        .map_err(|e| format!("ENOENT: project folder does not exist ({sanitized}): {e}"))?;
    if !canonical.is_dir() {
        return Err(format!("ENOTDIR: path is not a directory: {sanitized}"));
    }
    Ok(canonical)
}

/// Validates a repository-relative file path so it cannot escape the project root or touch `.git`.
pub fn validate_repo_relative_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("EINVAL: file path must not be empty".to_owned());
    }
    if trimmed.contains('\0') || trimmed.contains('\\') {
        return Err(format!("EINVAL: unsafe path: {trimmed}"));
    }
    let cleaned = clean_relative_path(trimmed);
    if cleaned.is_empty() || !is_safe_relative_path(&cleaned) {
        return Err(format!("EINVAL: path escapes project root: {trimmed}"));
    }
    Ok(cleaned)
}

/// Resolves and canonicalizes a file path strictly inside `canonical_root`, rejecting both `..`
/// traversal and symlinks that escape the project directory.
fn resolve_contained_file_path(
    canonical_root: &Path,
    relative_path: &str,
) -> Result<(String, PathBuf), String> {
    let clean = validate_repo_relative_path(relative_path)?;
    let mut joined = canonical_root.to_path_buf();
    for segment in clean.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!("EINVAL: invalid path segment: {relative_path}"));
        }
        joined.push(segment);
    }
    let canonical_target =
        fs::canonicalize(&joined).map_err(|e| format!("ENOENT: cannot access {clean}: {e}"))?;
    if !canonical_path_strictly_inside(&canonical_target, canonical_root) {
        return Err(format!("EACCES: path escapes project root: {clean}"));
    }
    Ok((clean, canonical_target))
}

/// Ref prefix for non-destructive Brulion working-tree checkpoints.
const CHECKPOINT_REF_PREFIX: &str = "refs/brulion/checkpoints/";

fn is_safe_stash_ref(raw: &str) -> bool {
    if raw.is_empty() || raw.starts_with('-') {
        return false;
    }
    if let Some(id) = raw.strip_prefix(CHECKPOINT_REF_PREFIX) {
        return !id.is_empty()
            && id.len() <= 128
            && !id.contains("..")
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    }
    if let Some(inner) = raw
        .strip_prefix("stash@{")
        .and_then(|s| s.strip_suffix('}'))
    {
        return !inner.is_empty()
            && inner.len() <= 6
            && inner.as_bytes().iter().all(u8::is_ascii_digit);
    }
    (7..=64).contains(&raw.len()) && raw.as_bytes().iter().all(u8::is_ascii_hexdigit)
}

struct BoundedCommandOutput {
    exit_code: i32,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    stdout_truncated: bool,
    truncated: bool,
    timed_out: bool,
    killed_by_sigpipe: bool,
    duration_ms: u64,
}

#[cfg(unix)]
fn status_is_sigpipe(status: &std::process::ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    status.signal() == Some(13) || status.code() == Some(141)
}

#[cfg(not(unix))]
fn status_is_sigpipe(status: &std::process::ExitStatus) -> bool {
    status.code() == Some(141)
}

fn read_bounded<R: Read>(mut reader: R, cap: usize, close_on_cap: bool) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut truncated = false;
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() < cap {
                    let take = (cap - out.len()).min(n);
                    out.extend_from_slice(&chunk[..take]);
                    if take < n {
                        truncated = true;
                        if close_on_cap {
                            break;
                        }
                    }
                } else {
                    truncated = true;
                    if close_on_cap {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    (out, truncated)
}

fn run_bounded_command(
    cmd: Command,
    timeout: Duration,
    output_cap: usize,
) -> Result<BoundedCommandOutput, String> {
    run_bounded_command_with_cap_policy(cmd, timeout, output_cap, false)
}

fn run_bounded_command_with_cap_policy(
    mut cmd: Command,
    timeout: Duration,
    output_cap: usize,
    close_stdout_on_cap: bool,
) -> Result<BoundedCommandOutput, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let started = Instant::now();
    let mut child = cmd.spawn().map_err(|e| format!("EIO: {e}"))?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let out_thread = stdout_pipe
        .map(|pipe| thread::spawn(move || read_bounded(pipe, output_cap, close_stdout_on_cap)));
    let err_thread =
        stderr_pipe.map(|pipe| thread::spawn(move || read_bounded(pipe, output_cap, false)));

    let mut timed_out = false;
    let mut killed_by_sigpipe = false;
    let exit_code = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                killed_by_sigpipe = status_is_sigpipe(&status);
                break status.code().unwrap_or(-1);
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break 124;
                }
                thread::sleep(PROCESS_POLL_INTERVAL);
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("EIO: failed waiting for child process: {e}"));
            }
        }
    };

    let (stdout, out_trunc) = out_thread
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let (stderr, err_trunc) = err_thread
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    Ok(BoundedCommandOutput {
        exit_code,
        stdout,
        stderr,
        stdout_truncated: out_trunc,
        truncated: out_trunc || err_trunc || timed_out,
        timed_out,
        killed_by_sigpipe,
        duration_ms,
    })
}

fn run_git_raw(
    root: &Path,
    args: &[&str],
    read_only: bool,
    output_cap: usize,
) -> Result<BoundedCommandOutput, String> {
    run_git_raw_with_cap_policy(root, args, read_only, output_cap, false)
}

fn run_git_raw_with_cap_policy(
    root: &Path,
    args: &[&str],
    read_only: bool,
    output_cap: usize,
    close_stdout_on_cap: bool,
) -> Result<BoundedCommandOutput, String> {
    let mut cmd = Command::new("git");
    // Disable glob and magic pathspec expansion (`*`, `?`, `[...]`, `:(...)`) on every git call
    // so filenames like `pages/[id].tsx` never match unrelated sibling files.
    cmd.arg("--literal-pathspecs")
        .args(args)
        .current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    if read_only {
        cmd.env("GIT_OPTIONAL_LOCKS", "0");
    }
    run_bounded_command_with_cap_policy(cmd, GIT_COMMAND_TIMEOUT, output_cap, close_stdout_on_cap)
        .map_err(|e| format!("git failed: {e}"))
}

fn is_broken_pipe_after_truncation(out: &BoundedCommandOutput) -> bool {
    if !out.stdout_truncated || out.stdout.is_empty() {
        return false;
    }
    if out.killed_by_sigpipe || out.exit_code == 141 || out.timed_out {
        return true;
    }
    let stderr_lower = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
    stderr_lower.contains("broken pipe")
        || stderr_lower.contains("epipe")
        || stderr_lower.contains("write failure on standard output")
}

fn git_error_message(args: &[&str], output: &BoundedCommandOutput) -> String {
    if output.timed_out {
        return format!(
            "git {} timed out",
            args.first().copied().unwrap_or_default()
        );
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !stderr.is_empty() {
        return stderr;
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !stdout.is_empty() {
        return stdout;
    }
    format!(
        "git {} exited with code {}",
        args.first().copied().unwrap_or_default(),
        output.exit_code
    )
}

fn is_git_worktree(root: &Path) -> bool {
    let Ok(out) = run_git_raw(root, &["rev-parse", "--is-inside-work-tree"], true, 1024) else {
        return false;
    };
    out.exit_code == 0 && String::from_utf8_lossy(&out.stdout).trim() == "true"
}

fn has_head_commit(root: &Path) -> bool {
    run_git_raw(
        root,
        &["rev-parse", "--verify", "--quiet", "HEAD"],
        true,
        256,
    )
    .is_ok_and(|out| out.exit_code == 0)
}

fn probe_project_dto(record: &PersistedCodeProject) -> CodeProjectDto {
    let mut dto = CodeProjectDto {
        id: record.id.clone(),
        name: record.name.clone(),
        root_path: record.root_path.clone(),
        added_at: record.added_at.clone(),
        is_git_repo: false,
        current_branch: String::new(),
        dirty_count: 0,
    };
    let Ok(canonical) = canonicalize_existing_dir(&record.root_path) else {
        return dto;
    };
    if !is_git_worktree(&canonical) {
        return dto;
    }
    dto.is_git_repo = true;
    if let Ok(out) = run_git_raw(
        &canonical,
        &["status", "--porcelain=v2", "--branch", "-z"],
        true,
        MAX_TERMINAL_OUTPUT_BYTES,
    ) && out.exit_code == 0
    {
        let parsed = parse_status(&out.stdout);
        dto.current_branch = if parsed.branch.detached {
            "(detached)".to_owned()
        } else {
            parsed.branch.head
        };
        dto.dirty_count = parsed
            .entries
            .iter()
            .filter(|e| e.kind != EntryKind::Ignored)
            .count();
    }
    dto
}

fn change_for_entry_side(entry: &StatusEntry, staged_side: bool) -> Change {
    match entry.kind {
        EntryKind::Unmerged => Change::Conflicted,
        EntryKind::Untracked => Change::Untracked,
        EntryKind::Ignored => Change::Ignored,
        EntryKind::Renamed if staged_side => Change::Renamed,
        EntryKind::Copied if staged_side => Change::Added,
        EntryKind::Ordinary | EntryKind::Renamed | EntryKind::Copied => {
            let code = if staged_side {
                entry.staged
            } else {
                entry.unstaged
            };
            if matches!(code, '.' | '?' | '!') {
                change_of(entry)
            } else {
                change_of_raw_status(code)
            }
        }
    }
}

fn entry_to_dto(entry: &StatusEntry, change: Change) -> GitFileEntryDto {
    GitFileEntryDto {
        path: entry.path.clone(),
        old_path: entry.old_path.clone(),
        status: change_name(change).to_owned(),
        letter: change_letter(change).to_owned(),
        staged_code: entry.staged.to_string(),
        unstaged_code: entry.unstaged.to_string(),
    }
}

/// Computes the full Git status, branches, worktrees, and recent commits for `canonical_root`.
pub fn compute_git_status(canonical_root: &Path) -> Result<GitStatusDto, String> {
    if !is_git_worktree(canonical_root) {
        return Ok(GitStatusDto::default());
    }

    let status_out = run_git_raw(
        canonical_root,
        &["status", "--porcelain=v2", "--branch", "-z"],
        true,
        MAX_TERMINAL_OUTPUT_BYTES,
    )?;
    if status_out.exit_code != 0 {
        return Err(git_error_message(&["status"], &status_out));
    }
    let parsed_status = parse_status(&status_out.stdout);

    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    let mut untracked = Vec::new();
    for entry in &parsed_status.entries {
        match entry.kind {
            EntryKind::Ignored => continue,
            EntryKind::Untracked => {
                untracked.push(entry_to_dto(entry, Change::Untracked));
            }
            EntryKind::Unmerged => {
                unstaged.push(entry_to_dto(entry, Change::Conflicted));
            }
            EntryKind::Ordinary | EntryKind::Renamed | EntryKind::Copied => {
                if !matches!(entry.staged, '.' | '?' | '!') {
                    let ch = change_for_entry_side(entry, true);
                    staged.push(entry_to_dto(entry, ch));
                }
                if !matches!(entry.unstaged, '.' | '?' | '!') {
                    let ch = change_for_entry_side(entry, false);
                    unstaged.push(entry_to_dto(entry, ch));
                }
            }
        }
    }

    let branch_fmt = format!("--format={}", branch_format());
    let branches = match run_git_raw(
        canonical_root,
        &["branch", "--list", &branch_fmt],
        true,
        MAX_DIFF_PREVIEW_BYTES,
    ) {
        Ok(out) if out.exit_code == 0 => parse_branches(&out.stdout)
            .into_iter()
            .map(|b| GitBranchDto {
                name: b.name,
                current: b.current,
                remote: b.remote,
                upstream: b.upstream,
                ahead: b.ahead,
                behind: b.behind,
                oid: b.oid,
            })
            .collect(),
        _ => Vec::new(),
    };

    let worktrees = match run_git_raw(
        canonical_root,
        &["worktree", "list", "--porcelain"],
        true,
        MAX_DIFF_PREVIEW_BYTES,
    ) {
        Ok(out) if out.exit_code == 0 => parse_worktrees(&out.stdout)
            .into_iter()
            .map(|w| GitWorktreeDto {
                path: normalize_root_str(&w.path),
                branch: w.branch,
                head: w.head,
                bare: w.bare,
                detached: w.detached,
                locked: w.locked,
            })
            .collect(),
        _ => Vec::new(),
    };

    let log_limit = MAX_COMMIT_LOG.to_string();
    let log_fmt = format!("--format={}", log_format());
    let recent_commits = match run_git_raw(
        canonical_root,
        &["log", "-n", &log_limit, &log_fmt],
        true,
        MAX_DIFF_PREVIEW_BYTES,
    ) {
        Ok(out) if out.exit_code == 0 => parse_log(&out.stdout)
            .into_iter()
            .map(|c| {
                let short_oid: String = c.oid.chars().take(7).collect();
                GitCommitDto {
                    oid: c.oid,
                    short_oid,
                    author_name: c.author_name,
                    author_email: c.author_email,
                    author_time: c.author_time,
                    subject: c.subject,
                }
            })
            .collect(),
        _ => Vec::new(),
    };

    let branch_name = if parsed_status.branch.detached {
        "(detached)".to_owned()
    } else {
        parsed_status.branch.head
    };

    Ok(GitStatusDto {
        is_git_repo: true,
        branch: branch_name,
        detached: parsed_status.branch.detached,
        initial: parsed_status.branch.initial,
        upstream: parsed_status.branch.upstream,
        ahead: parsed_status.branch.ahead,
        behind: parsed_status.branch.behind,
        staged,
        unstaged,
        untracked,
        branches,
        worktrees,
        recent_commits,
    })
}

fn read_bounded_file(path: &Path, max_bytes: usize) -> Result<(Vec<u8>, bool), String> {
    let file =
        fs::File::open(path).map_err(|e| format!("EIO: cannot open {}: {e}", path.display()))?;
    let limit = u64::try_from(max_bytes)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut buf = Vec::new();
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|e| format!("EIO: cannot read {}: {e}", path.display()))?;
    let truncated = buf.len() > max_bytes;
    if truncated {
        buf.truncate(max_bytes);
    }
    Ok((buf, truncated))
}

/// Trims an incomplete trailing UTF-8 byte sequence (at most 3 bytes) when a buffer was cut at
/// an arbitrary byte offset.
fn trim_incomplete_utf8_tail(bytes: &mut Vec<u8>) {
    if bytes.is_empty() {
        return;
    }
    let len = bytes.len();
    let mut start = len - 1;
    while start > 0 && len - start < 4 && (bytes[start] & 0xC0) == 0x80 {
        start -= 1;
    }
    if let Err(err) = std::str::from_utf8(&bytes[start..])
        && err.error_len().is_none()
    {
        bytes.truncate(start);
    }
}

/// Truncates a capped unified diff cleanly on a `\n` line boundary (preserving at least one body
/// line when the first diff line itself exceeds the byte cap).
fn truncate_diff_at_line_boundary(bytes: &mut Vec<u8>) {
    if let Some(last_nl) = bytes.iter().rposition(|&b| b == b'\n') {
        let prefix = &bytes[..=last_nl];
        let has_hunk_body = prefix
            .windows(4)
            .position(|w| w == b"\n@@ ")
            .and_then(|hunk_pos| {
                let after_marker = hunk_pos + 1;
                prefix[after_marker..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map(|header_end| after_marker + header_end + 1)
            })
            .is_some_and(|body_start| body_start < prefix.len());
        if has_hunk_body {
            bytes.truncate(last_nl + 1);
            return;
        }
    }
    trim_incomplete_utf8_tail(bytes);
    if !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }
}

/// Truncates a capped untracked text file cleanly on a `\n` line boundary (or UTF-8 char boundary
/// if the file is a single long line with no newline).
fn truncate_text_at_line_boundary(bytes: &mut Vec<u8>) {
    if let Some(last_nl) = bytes.iter().rposition(|&b| b == b'\n') {
        bytes.truncate(last_nl + 1);
    } else {
        trim_incomplete_utf8_tail(bytes);
    }
}

fn synthesize_untracked_diff(file_path: &str, bytes: &[u8], truncated: bool) -> Vec<u8> {
    if bytes.is_empty() {
        return format!(
            "diff --git a/{file_path} b/{file_path}\nnew file mode 100644\n--- /dev/null\n+++ b/{file_path}\n"
        )
        .into_bytes();
    }
    let mut raw_lines: Vec<&[u8]> = bytes.split(|&b| b == b'\n').collect();
    let ends_with_lf = bytes.ends_with(b"\n");
    if ends_with_lf {
        raw_lines.pop();
    }
    let count = raw_lines.len();
    let mut out = format!(
        "diff --git a/{file_path} b/{file_path}\nnew file mode 100644\n--- /dev/null\n+++ b/{file_path}\n@@ -0,0 +1,{count} @@\n"
    )
    .into_bytes();
    for line in raw_lines {
        out.push(b'+');
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    if !ends_with_lf && !truncated {
        out.extend_from_slice(b"\\ No newline at end of file\n");
    }
    out
}

fn patch_to_hunk_dtos(patch: &FilePatch) -> Vec<DiffHunkDto> {
    patch
        .hunks
        .iter()
        .map(|h| {
            let section = String::from_utf8_lossy(&h.section).into_owned();
            let header = if section.is_empty() {
                format!(
                    "@@ -{},{} +{},{} @@",
                    h.old_start, h.old_lines, h.new_start, h.new_lines
                )
            } else {
                format!(
                    "@@ -{},{} +{},{} @@ {section}",
                    h.old_start, h.old_lines, h.new_start, h.new_lines
                )
            };
            let mut old_no = h.old_start;
            let mut new_no = h.new_start;
            let mut lines = Vec::with_capacity(h.lines.len());
            for raw in &h.lines {
                let line = raw.strip_suffix(b"\r").unwrap_or(raw);
                match line.first().copied() {
                    Some(b'+') => {
                        lines.push(DiffLineDto {
                            kind: "add".to_owned(),
                            prefix: "+".to_owned(),
                            text: String::from_utf8_lossy(&line[1..]).into_owned(),
                            old_line: None,
                            new_line: Some(new_no),
                        });
                        new_no = new_no.wrapping_add(1);
                    }
                    Some(b'-') => {
                        lines.push(DiffLineDto {
                            kind: "del".to_owned(),
                            prefix: "-".to_owned(),
                            text: String::from_utf8_lossy(&line[1..]).into_owned(),
                            old_line: Some(old_no),
                            new_line: None,
                        });
                        old_no = old_no.wrapping_add(1);
                    }
                    Some(b'\\') => {
                        lines.push(DiffLineDto {
                            kind: "meta".to_owned(),
                            prefix: "\\".to_owned(),
                            text: String::from_utf8_lossy(line).into_owned(),
                            old_line: None,
                            new_line: None,
                        });
                    }
                    _ => {
                        let body = line.get(1..).unwrap_or_default();
                        lines.push(DiffLineDto {
                            kind: "context".to_owned(),
                            prefix: " ".to_owned(),
                            text: String::from_utf8_lossy(body).into_owned(),
                            old_line: Some(old_no),
                            new_line: Some(new_no),
                        });
                        old_no = old_no.wrapping_add(1);
                        new_no = new_no.wrapping_add(1);
                    }
                }
            }
            DiffHunkDto {
                header,
                old_start: h.old_start,
                old_lines: h.old_lines,
                new_start: h.new_start,
                new_lines: h.new_lines,
                section,
                lines,
            }
        })
        .collect()
}

/// Computes the unified diff (and parsed `brulion-gitcli` hunks) for one file in `canonical_root`.
pub fn compute_git_diff(
    canonical_root: &Path,
    file_path: &str,
    staged: bool,
) -> Result<GitDiffDto, String> {
    let clean = validate_repo_relative_path(file_path)?;
    let mut args = vec!["diff", "--no-color", "--unified=3"];
    if staged {
        args.push("--cached");
    }
    args.push("--");
    args.push(&clean);

    let out =
        run_git_raw_with_cap_policy(canonical_root, &args, true, MAX_DIFF_PREVIEW_BYTES, true)?;
    if out.exit_code != 0 && !is_broken_pipe_after_truncation(&out) {
        return Err(git_error_message(&args, &out));
    }

    let mut diff_truncated = out.stdout_truncated;
    let raw_bytes = if out.stdout.is_empty() && !staged {
        // Check if this is an untracked regular file inside the project root.
        let is_untracked = run_git_raw(
            canonical_root,
            &["status", "--porcelain=v2", "-z", "-uall", "--", &clean],
            true,
            8 * 1024,
        )
        .is_ok_and(|st| {
            st.exit_code == 0
                && parse_status(&st.stdout)
                    .entries
                    .iter()
                    .any(|e| e.kind == EntryKind::Untracked && e.path == clean)
        });

        if is_untracked {
            let (_, target) = resolve_contained_file_path(canonical_root, &clean)?;
            if target.is_file() {
                let (mut content_bytes, file_truncated) =
                    read_bounded_file(&target, MAX_DIFF_PREVIEW_BYTES)?;
                diff_truncated = file_truncated;
                if looks_binary(&content_bytes) {
                    return Ok(GitDiffDto {
                        file_path: clean,
                        staged,
                        is_binary: true,
                        truncated: file_truncated,
                        hunks: Vec::new(),
                        raw_diff: "Binary file (untracked)".to_owned(),
                    });
                }
                if file_truncated {
                    truncate_text_at_line_boundary(&mut content_bytes);
                }
                synthesize_untracked_diff(&clean, &content_bytes, file_truncated)
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        }
    } else {
        let mut bytes = out.stdout;
        if diff_truncated {
            truncate_diff_at_line_boundary(&mut bytes);
        }
        bytes
    };

    let patch = if diff_truncated {
        parse_patch_preview(&raw_bytes)
    } else {
        parse_patch(&raw_bytes)
    };
    let hunks = patch_to_hunk_dtos(&patch);
    let raw_diff = String::from_utf8_lossy(&raw_bytes).into_owned();

    Ok(GitDiffDto {
        file_path: clean,
        staged,
        is_binary: patch.binary,
        truncated: diff_truncated,
        hunks,
        raw_diff,
    })
}

/// Stages or unstages validated relative paths and returns the updated repository status.
pub fn git_stage_paths(
    canonical_root: &Path,
    paths: &[String],
    unstage: bool,
) -> Result<GitStatusDto, String> {
    if paths.is_empty() {
        return Err("EINVAL: paths must not be empty".to_owned());
    }
    let mut cleaned = Vec::with_capacity(paths.len());
    for raw in paths {
        cleaned.push(validate_repo_relative_path(raw)?);
    }

    let mut args: Vec<&str> = if unstage {
        if has_head_commit(canonical_root) {
            vec!["restore", "--staged", "--"]
        } else {
            vec!["rm", "--cached", "-f", "--"]
        }
    } else {
        vec!["add", "--"]
    };
    for p in &cleaned {
        args.push(p.as_str());
    }

    let out = run_git_raw(canonical_root, &args, false, 64 * 1024)?;
    if out.exit_code != 0 {
        return Err(git_error_message(&args, &out));
    }
    compute_git_status(canonical_root)
}

/// Removes an untracked file or directory strictly inside `canonical_root` without following
/// escaping symlinks.
fn remove_untracked_inside_root(canonical_root: &Path, clean_rel: &str) -> Result<(), String> {
    let mut joined = canonical_root.to_path_buf();
    for segment in clean_rel.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!("EINVAL: invalid path segment: {clean_rel}"));
        }
        joined.push(segment);
    }
    let Some(parent) = joined.parent() else {
        return Err(format!("EINVAL: invalid untracked path: {clean_rel}"));
    };
    let canonical_parent =
        fs::canonicalize(parent).map_err(|e| format!("ENOENT: cannot access {clean_rel}: {e}"))?;
    if !canonical_path_eq_or_inside(&canonical_parent, canonical_root) {
        return Err(format!("EACCES: path escapes project root: {clean_rel}"));
    }
    let meta = fs::symlink_metadata(&joined)
        .map_err(|e| format!("ENOENT: cannot inspect {clean_rel}: {e}"))?;
    if meta.file_type().is_symlink() || meta.is_file() {
        fs::remove_file(&joined).map_err(|e| format!("EIO: cannot remove {clean_rel}: {e}"))?;
    } else if meta.is_dir() {
        fs::remove_dir_all(&joined).map_err(|e| format!("EIO: cannot remove {clean_rel}: {e}"))?;
    }
    Ok(())
}

/// Discards unstaged working-tree edits for validated relative paths: removes untracked files
/// safely inside `canonical_root` and restores tracked files via `git checkout --`.
pub fn git_discard_paths(canonical_root: &Path, paths: &[String]) -> Result<CodeOkDto, String> {
    if paths.is_empty() {
        return Err("EINVAL: paths must not be empty".to_owned());
    }
    let mut cleaned = Vec::with_capacity(paths.len());
    for raw in paths {
        cleaned.push(validate_repo_relative_path(raw)?);
    }

    // Inspect git status for the requested paths so untracked files are deleted directly instead
    // of failing `git checkout --`.
    let mut status_args: Vec<&str> = vec!["status", "--porcelain=v2", "-z", "-uall", "--"];
    for p in &cleaned {
        status_args.push(p.as_str());
    }
    let mut untracked_set = std::collections::HashSet::new();
    if let Ok(st_out) = run_git_raw(
        canonical_root,
        &status_args,
        true,
        MAX_TERMINAL_OUTPUT_BYTES,
    ) && st_out.exit_code == 0
    {
        for entry in parse_status(&st_out.stdout).entries {
            if entry.kind == EntryKind::Untracked {
                untracked_set.insert(entry.path);
            }
        }
    }

    let mut tracked_paths: Vec<&str> = Vec::new();
    for p in &cleaned {
        if untracked_set.contains(p) {
            remove_untracked_inside_root(canonical_root, p)?;
        } else {
            tracked_paths.push(p.as_str());
        }
    }

    if !tracked_paths.is_empty() {
        let mut args: Vec<&str> = vec!["checkout", "--"];
        args.extend(tracked_paths);
        let out = run_git_raw(canonical_root, &args, false, 64 * 1024)?;
        if out.exit_code != 0 {
            return Err(git_error_message(&args, &out));
        }
    }
    Ok(CodeOkDto { ok: true })
}

/// Creates a Git commit directly via `git commit -m <message>`.
pub fn git_commit_changes(
    canonical_root: &Path,
    message: &str,
) -> Result<GitCommitResultDto, String> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err("EINVAL: commit message must not be empty".to_owned());
    }
    if trimmed.contains('\0') {
        return Err("EINVAL: commit message contains a NUL byte".to_owned());
    }
    if trimmed.chars().count() > MAX_COMMIT_MESSAGE_CHARS {
        return Err(format!(
            "EINVAL: commit message exceeds {MAX_COMMIT_MESSAGE_CHARS} characters"
        ));
    }

    let out = run_git_raw(canonical_root, &["commit", "-m", trimmed], false, 64 * 1024)?;
    if out.exit_code != 0 {
        return Err(git_error_message(&["commit"], &out));
    }
    let commit_sha = run_git_raw(canonical_root, &["rev-parse", "HEAD"], true, 256)
        .ok()
        .filter(|r| r.exit_code == 0)
        .map(|r| String::from_utf8_lossy(&r.stdout).trim().to_owned())
        .unwrap_or_default();
    let summary = subject_of(trimmed);

    Ok(GitCommitResultDto {
        ok: true,
        commit_sha,
        summary,
    })
}

/// Switches to an existing branch or creates and checks out a new branch.
pub fn git_switch_branch(
    canonical_root: &Path,
    branch: &str,
    create: bool,
) -> Result<GitBranchSwitchResultDto, String> {
    let trimmed = branch.trim();
    if !is_valid_branch_name(trimmed) {
        return Err(format!("EINVAL: invalid git branch name: {trimmed}"));
    }

    let args: Vec<&str> = if create {
        vec!["checkout", "-b", trimmed]
    } else {
        vec!["checkout", trimmed]
    };
    let out = run_git_raw(canonical_root, &args, false, 64 * 1024)?;
    if out.exit_code != 0 {
        return Err(git_error_message(&args, &out));
    }
    Ok(GitBranchSwitchResultDto {
        ok: true,
        branch: trimmed.to_owned(),
    })
}

fn list_git_checkpoints(canonical_root: &Path) -> Result<Vec<GitCheckpointDto>, String> {
    let mut checkpoints: Vec<GitCheckpointDto> = Vec::new();

    // 1. Non-destructive Brulion checkpoint refs (`refs/brulion/checkpoints/*`).
    if let Ok(ref_out) = run_git_raw(
        canonical_root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)%1f%(objectname)%1f%(committerdate:unix)%1f%(contents:subject)",
            "refs/brulion/checkpoints",
        ],
        true,
        MAX_DIFF_PREVIEW_BYTES,
    ) && ref_out.exit_code == 0
    {
        let stdout = String::from_utf8_lossy(&ref_out.stdout);
        for line in stdout.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let mut parts = line.split('\x1f');
            let ref_name = parts.next().unwrap_or_default().trim().to_owned();
            let oid = parts.next().unwrap_or_default().trim().to_owned();
            let time = parts
                .next()
                .and_then(|s| s.trim().parse::<i64>().ok())
                .unwrap_or(0);
            let subject = parts.next().unwrap_or_default().trim().to_owned();
            let (branch, message) = if let Some(rest) = subject
                .strip_prefix("On ")
                .or_else(|| subject.strip_prefix("WIP on "))
            {
                if let Some((b, m)) = rest.split_once(": ") {
                    (b.to_owned(), m.to_owned())
                } else {
                    (String::new(), subject)
                }
            } else {
                (String::new(), subject)
            };
            if !ref_name.is_empty() {
                let idx = u32::try_from(checkpoints.len()).unwrap_or(u32::MAX);
                checkpoints.push(GitCheckpointDto {
                    stash_ref: ref_name,
                    index: idx,
                    oid,
                    time,
                    branch,
                    message,
                });
            }
        }
    }

    // 2. Backwards compatibility: include existing `git stash list` entries too.
    let fmt = format!("--format={}", stash_format());
    let out = run_git_raw(
        canonical_root,
        &["stash", "list", &fmt],
        true,
        MAX_DIFF_PREVIEW_BYTES,
    )?;
    if out.exit_code != 0 {
        return Err(git_error_message(&["stash", "list"], &out));
    }
    let stashes = parse_stashes(&out.stdout);
    for s in stashes {
        checkpoints.push(GitCheckpointDto {
            stash_ref: format!("stash@{{{}}}", s.index),
            index: u32::try_from(checkpoints.len()).unwrap_or(s.index),
            oid: s.oid,
            time: s.time,
            branch: s.branch,
            message: s.message,
        });
    }
    Ok(checkpoints)
}

/// Creates (non-destructively via `git stash create` + `refs/brulion/checkpoints/*`), lists, or
/// applies/restores Git checkpoints for `canonical_root`.
pub fn git_checkpoint_action(
    canonical_root: &Path,
    action: Option<&str>,
    label: Option<&str>,
    stash_ref: Option<&str>,
) -> Result<GitCheckpointResultDto, String> {
    let mode = action
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("create");

    match mode {
        "list" => {
            let checkpoints = list_git_checkpoints(canonical_root)?;
            let count = checkpoints.len();
            Ok(GitCheckpointResultDto {
                ok: true,
                checkpoints,
                message: format!("{count} checkpoints"),
            })
        }
        "create" => {
            let sanitized_label: String = label
                .unwrap_or_default()
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect::<String>()
                .trim()
                .chars()
                .take(MAX_CHECKPOINT_LABEL_CHARS)
                .collect();
            let final_label = if sanitized_label.is_empty() {
                "brulion-checkpoint".to_owned()
            } else {
                sanitized_label
            };
            // `git stash create` captures staged & unstaged working-tree edits into a stash
            // commit object WITHOUT wiping or modifying the user's working tree.
            let create_out = run_git_raw(
                canonical_root,
                &["stash", "create", &final_label],
                false,
                64 * 1024,
            )?;
            if create_out.exit_code != 0 {
                return Err(git_error_message(&["stash", "create"], &create_out));
            }
            let oid = String::from_utf8_lossy(&create_out.stdout)
                .trim()
                .to_owned();
            if oid.is_empty() {
                let checkpoints = list_git_checkpoints(canonical_root)?;
                return Ok(GitCheckpointResultDto {
                    ok: true,
                    checkpoints,
                    message: "No local tracked changes to checkpoint".to_owned(),
                });
            }
            let suffix: String = new_token()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .take(8)
                .collect();
            let cp_id = format!("cp-{}-{suffix}", Timestamp::now().as_millisecond());
            let ref_name = format!("{CHECKPOINT_REF_PREFIX}{cp_id}");
            let ref_out = run_git_raw(
                canonical_root,
                &["update-ref", "-m", &final_label, &ref_name, &oid],
                false,
                64 * 1024,
            )?;
            if ref_out.exit_code != 0 {
                return Err(git_error_message(&["update-ref"], &ref_out));
            }
            let checkpoints = list_git_checkpoints(canonical_root)?;
            Ok(GitCheckpointResultDto {
                ok: true,
                checkpoints,
                message: format!("Created checkpoint: {final_label}"),
            })
        }
        "apply" | "restore" => {
            let checkpoints_before = list_git_checkpoints(canonical_root)?;
            let target_ref = stash_ref
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| checkpoints_before.first().map(|c| c.stash_ref.clone()))
                .unwrap_or_else(|| "stash@{0}".to_owned());
            if !is_safe_stash_ref(&target_ref) {
                return Err(format!("EINVAL: invalid stash reference: {target_ref}"));
            }
            let out = run_git_raw(
                canonical_root,
                &["stash", "apply", &target_ref],
                false,
                64 * 1024,
            )?;
            if out.exit_code != 0 {
                return Err(git_error_message(&["stash", "apply"], &out));
            }
            let checkpoints = list_git_checkpoints(canonical_root)?;
            Ok(GitCheckpointResultDto {
                ok: true,
                checkpoints,
                message: format!("Applied checkpoint {target_ref}"),
            })
        }
        other => Err(format!("EINVAL: unsupported checkpoint action: {other}")),
    }
}

// ---------------------------------------------------------------------------
// Workspace File Index & Safe Source Reader (`brulion-codefiles`)
// ---------------------------------------------------------------------------

struct OsWalkFs {
    root: PathBuf,
}

impl WalkFs for OsWalkFs {
    fn entries(&self, relative: &str) -> Vec<DirEntry> {
        let dir = if relative.is_empty() {
            self.root.clone()
        } else {
            self.root.join(relative)
        };
        let Ok(read_dir) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in read_dir.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let is_symlink = ft.is_symlink();
            let is_dir = !is_symlink && ft.is_dir();
            if !is_dir && is_secret_file_name(&name) {
                continue;
            }
            out.push(DirEntry {
                name,
                is_dir,
                is_symlink,
            });
        }
        out
    }
}

struct OsViewerFs {
    canonical_root: PathBuf,
}

impl ViewerFs for OsViewerFs {
    fn stat(&self, path: &str) -> FileStat {
        let Ok((_, target)) = resolve_contained_file_path(&self.canonical_root, path) else {
            return FileStat::Missing;
        };
        match fs::metadata(&target) {
            Ok(meta) if meta.is_dir() => FileStat::Folder,
            Ok(meta) => FileStat::File {
                size: i64::try_from(meta.len()).unwrap_or(i64::MAX),
            },
            Err(_) => FileStat::Missing,
        }
    }

    fn read_start(&self, path: &str, max: i64) -> Option<Vec<u8>> {
        let (_, target) = resolve_contained_file_path(&self.canonical_root, path).ok()?;
        let file = fs::File::open(target).ok()?;
        let limit = u64::try_from(max.max(0)).unwrap_or(0);
        let mut buf = Vec::new();
        file.take(limit).read_to_end(&mut buf).ok()?;
        Some(buf)
    }
}

fn path_has_skipped_dir(rel_path: &str) -> bool {
    let mut parts = rel_path.split('/').peekable();
    while let Some(part) = parts.next() {
        // Only directory components (not the leaf file name) are tested against `skipped_folder`.
        if parts.peek().is_some() && skipped_folder(part) {
            return true;
        }
    }
    false
}

/// A file whose name says that it holds secrets. Git knows from `.gitignore` what to leave out; in
/// a folder without git the walk leaves these out.
fn is_secret_file_name(name: &str) -> bool {
    const NAMES: [&str; 9] = [
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
        ".netrc",
        ".npmrc",
        ".pypirc",
        ".pgpass",
        ".git-credentials",
    ];
    const ENDINGS: [&str; 8] = [
        ".pem",
        ".key",
        ".p12",
        ".pfx",
        ".jks",
        ".keystore",
        ".kdbx",
        ".ppk",
    ];
    let name = name.to_lowercase();
    name.starts_with(".env")
        || NAMES.contains(&name.as_str())
        || ENDINGS.iter().any(|ending| name.ends_with(ending))
}

/// The paths of `git ls-files -z`; of an output cut at its limit the last, incomplete one is
/// dropped.
fn listed_paths(stdout: &[u8], cut: bool) -> Vec<String> {
    let whole = if cut {
        let end = stdout.iter().rposition(|&b| b == 0).unwrap_or(0);
        &stdout[..end]
    } else {
        stdout
    };
    whole
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| clean_relative_path(&String::from_utf8_lossy(p)))
        .filter(|p| !p.is_empty() && !path_has_skipped_dir(p))
        .collect()
}

/// A project's files and folders as Brulion offers them: what git tracks or would track, else a
/// walk of the folder. The one list for the Files tab, a composer's "@" and the files a message
/// hands to an agent, so that nothing goes to an agent that was never offered.
struct ProjectFileIndex {
    files: FileIndex,
    /// A very large project is not in it whole.
    truncated: bool,
}

fn build_project_file_index(canonical_root: &Path) -> ProjectFileIndex {
    let (files, cut) = if is_git_worktree(canonical_root)
        && let Ok(out) = run_git_raw(
            canonical_root,
            &[
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ],
            true,
            MAX_FILE_LIST_BYTES,
        )
        && out.exit_code == 0
    {
        let paths = listed_paths(&out.stdout, out.stdout_truncated);
        (
            FileIndex::from_paths(&paths, MAX_WALK_INDEX_ENTRIES),
            out.stdout_truncated,
        )
    } else {
        let walk_fs = OsWalkFs {
            root: canonical_root.to_path_buf(),
        };
        (
            FileIndex::walk(&walk_fs, MAX_WALK_INDEX_ENTRIES, None),
            false,
        )
    };
    ProjectFileIndex {
        truncated: cut || files.truncated(),
        files,
    }
}

/// The index of the project asked for last, kept for [`INDEX_KEPT_FOR`]: a search asks at every
/// key, and each index costs two git processes.
struct RecentIndex(Mutex<Option<(PathBuf, Instant, Arc<ProjectFileIndex>)>>);

static RECENT_INDEX: RecentIndex = RecentIndex(Mutex::new(None));

impl RecentIndex {
    /// The index of `canonical_root`; `anew`: built now whatever is kept. The lock is held while it
    /// is built, so that keys typed meanwhile wait for the one index instead of building theirs.
    fn get(&self, canonical_root: &Path, anew: bool) -> Arc<ProjectFileIndex> {
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !anew
            && let Some((root, built, index)) = kept.as_ref()
            && root == canonical_root
            && built.elapsed() < INDEX_KEPT_FOR
        {
            return Arc::clone(index);
        }
        let index = Arc::new(build_project_file_index(canonical_root));
        *kept = Some((
            canonical_root.to_path_buf(),
            Instant::now(),
            Arc::clone(&index),
        ));
        index
    }
}

/// Indexes workspace files and ranks them via `brulion_codefiles::FileIndex` fuzzy matching;
/// with `folders`, the folders that hold them too (a composer's "@", docs/CODE-FILES.md).
pub fn list_project_files(
    canonical_root: &Path,
    query: Option<&str>,
    limit: Option<usize>,
    folders: bool,
) -> CodeFilesListDto {
    let effective_limit = limit
        .unwrap_or(DEFAULT_FILES_LIMIT)
        .clamp(1, MAX_FILES_LIMIT);
    let raw_query = query.unwrap_or_default().trim();
    let effective_query = raw_query.strip_prefix('@').unwrap_or(raw_query).trim();
    // An empty query opens a list (the Files tab, a new "@"): it shows what is there now.
    let recent = RECENT_INDEX.get(canonical_root, effective_query.is_empty());
    let index = &recent.files;

    let kinds = if folders { Kinds::All } else { Kinds::Files };
    let hits = index.search(effective_query, effective_limit, kinds);
    let files = hits
        .into_iter()
        .map(|hit| {
            let path = index.path(hit.entry).to_owned();
            let name = index.name(hit.entry).to_owned();
            let is_folder = index.is_folder(hit.entry);
            let (language, size_bytes) = if is_folder {
                (String::new(), 0)
            } else {
                let size = fs::metadata(canonical_root.join(&path)).map_or(0, |m| m.len());
                (language_for_path(&path).to_owned(), size)
            };
            CodeFileEntryDto {
                path,
                name,
                language,
                score: hit.score,
                size_bytes,
                is_folder,
            }
        })
        .collect();

    CodeFilesListDto {
        files,
        total_count: index.file_count(),
        truncated: recent.truncated,
    }
}

/// The files of `folder` that a message names with "@" (`@src/main.rs`, `@"docs/a b.md"`), at most
/// `max`, each once, relative to it. Only what the project's index has (built now, as "@" offers
/// it): a file git ignores, a secret, a folder, something not there or outside `folder` is left
/// out, also when a symbolic link leads to it.
pub(crate) fn mentioned_project_files(folder: &Path, message: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut named = mentioned_paths(message);
    // A Mac and some phone keyboards turn the straight quotes of `@"a b.md"` into typographic ones
    // while one types on. The text as it stands goes first: a name may hold such quotes itself.
    named.extend(mentioned_paths(
        &message.replace(['„', '“', '”', '‟'], "\""),
    ));
    if named.is_empty() {
        return out;
    }
    let Ok(canonical_root) = canonicalize_clean(folder) else {
        return out;
    };
    let mut index = None;
    for path in named {
        if out.len() >= max {
            break;
        }
        let Ok((relative, target)) = resolve_contained_file_path(&canonical_root, &path) else {
            continue;
        };
        if !target.is_file() || out.contains(&relative) {
            continue;
        }
        let Some(real) = canonical_strip_prefix(&target, &canonical_root)
            .and_then(|p| p.to_str().map(|s| s.replace('\\', "/")))
        else {
            continue;
        };
        let index = index.get_or_insert_with(|| build_project_file_index(&canonical_root));
        if index.files.contains(&relative) && index.files.contains(&real) {
            out.push(relative);
        }
    }
    out
}

/// Safely reads a UTF-8 file inside `canonical_root` (bounded to 512 KiB) via `brulion-codefiles`.
pub fn read_project_file(
    canonical_root: &Path,
    relative_path: &str,
) -> Result<CodeFileContentDto, String> {
    let (clean, _) = resolve_contained_file_path(canonical_root, relative_path)?;
    let viewer_fs = OsViewerFs {
        canonical_root: canonical_root.to_path_buf(),
    };
    let max_bytes = i64::try_from(MAX_FILE_READ_BYTES).unwrap_or(512 * 1024);
    let vf = read_for_viewer(&viewer_fs, &clean, max_bytes);

    match vf.kind {
        FileKind::Text => {
            let line_count = if vf.text.is_empty() {
                0
            } else {
                vf.text.lines().count()
            };
            let language = language_for_path(&clean).to_owned();
            Ok(CodeFileContentDto {
                relative_path: clean,
                content: vf.text,
                line_count,
                language,
                truncated: vf.truncated,
            })
        }
        FileKind::Binary => Err(format!("EINVAL: binary file cannot be displayed: {clean}")),
        FileKind::Picture => Err(format!(
            "EINVAL: image file cannot be displayed as text: {clean}"
        )),
        FileKind::Folder => Err(format!("EISDIR: path is a directory: {clean}")),
        FileKind::Missing => Err(format!("ENOENT: file not found: {clean}")),
        FileKind::Unreadable => Err(format!("EACCES: file cannot be read: {clean}")),
    }
}

// ---------------------------------------------------------------------------
// Integrated Terminal Command Runner (`brulion-term`)
// ---------------------------------------------------------------------------

fn shell_command(command: &str) -> Command {
    #[cfg(target_os = "android")]
    {
        let mut cmd = Command::new("/system/bin/sh");
        cmd.arg("-c").arg(command);
        cmd
    }
    #[cfg(all(unix, not(target_os = "android")))]
    {
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg(command);
        cmd
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.arg("/C").arg(command);
        cmd
    }
}

/// Feeds raw ANSI/VT bytes through [`brulion_term::Terminal`] and extracts clean logical text
/// lines without escape sequences.
pub fn render_ansi_output_lines(raw: &[u8], cols: u16, rows: u16) -> Vec<String> {
    let cols_i32 = i32::from(cols).clamp(20, 400);
    let rows_i32 = i32::from(rows).clamp(5, 200);
    let mut term = Terminal::new(cols_i32, rows_i32, TERM_SCROLLBACK_LIMIT);
    term.screen_mut().set_new_line_mode(true);
    term.feed(raw);

    let screen = term.screen();
    let top = -(screen.history_size() as isize);
    let bottom = (screen.rows() as isize) - 1;
    let mut lines = Vec::new();
    let mut row_idx = top;
    while row_idx <= bottom {
        let logical = logical_line(screen, row_idx, false);
        row_idx = logical.last + 1;
        lines.push(logical.text);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// Executes a command inside `canonical_root` with a 30s timeout and 512 KiB output cap, then
/// decodes raw stdout + stderr cleanly through [`brulion_term::Terminal`].
pub fn exec_terminal_command(
    canonical_root: &Path,
    command: &str,
    cols: Option<u16>,
    rows: Option<u16>,
) -> Result<CodeTerminalExecDto, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("EINVAL: terminal command must not be empty".to_owned());
    }
    if trimmed.contains('\0') {
        return Err("EINVAL: terminal command contains a NUL byte".to_owned());
    }
    if trimmed.chars().count() > MAX_TERMINAL_COMMAND_CHARS {
        return Err(format!(
            "EINVAL: terminal command exceeds {MAX_TERMINAL_COMMAND_CHARS} characters"
        ));
    }

    let mut cmd = shell_command(trimmed);
    cmd.current_dir(canonical_root)
        .env("TERM", "xterm-256color")
        .env("CLICOLOR", "1");

    let out = run_bounded_command(cmd, TERMINAL_TIMEOUT, MAX_TERMINAL_OUTPUT_BYTES)?;

    let mut combined =
        Vec::with_capacity((out.stdout.len() + out.stderr.len()).min(MAX_TERMINAL_OUTPUT_BYTES));
    let mut truncated = out.truncated;
    if out.stdout.len() >= MAX_TERMINAL_OUTPUT_BYTES {
        combined.extend_from_slice(&out.stdout[..MAX_TERMINAL_OUTPUT_BYTES]);
        if !out.stderr.is_empty() {
            truncated = true;
        }
    } else {
        combined.extend_from_slice(&out.stdout);
        let remaining = MAX_TERMINAL_OUTPUT_BYTES - combined.len();
        if !out.stderr.is_empty() {
            if !combined.is_empty() && !combined.ends_with(b"\n") && remaining > 1 {
                combined.push(b'\n');
            }
            let rem_after_nl = MAX_TERMINAL_OUTPUT_BYTES - combined.len();
            let take = rem_after_nl.min(out.stderr.len());
            combined.extend_from_slice(&out.stderr[..take]);
            if take < out.stderr.len() {
                truncated = true;
            }
        }
    }

    let mut output_lines = render_ansi_output_lines(
        &combined,
        cols.unwrap_or(DEFAULT_TERM_COLS),
        rows.unwrap_or(DEFAULT_TERM_ROWS),
    );
    if out.timed_out {
        output_lines.push("[command timed out after 30s]".to_owned());
    }

    Ok(CodeTerminalExecDto {
        exit_code: out.exit_code,
        output_lines,
        cwd: normalize_root_str(&canonical_root.to_string_lossy()),
        duration_ms: out.duration_ms,
        truncated,
    })
}

// ---------------------------------------------------------------------------
// Tauri IPC Commands (13 commands)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn code_projects_list<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<CodeProjectDto>, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let records = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.projects_snapshot()
        };
        Ok::<_, String>(records.iter().map(probe_project_dto).collect())
    })
    .await
    .map_err(|e| format!("Code projects list task failed: {e}"))?
}

#[tauri::command]
pub async fn code_projects_add<R: Runtime>(
    app: AppHandle<R>,
    root_path: String,
    name: Option<String>,
) -> Result<CodeProjectDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    let app_for_export = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let record = {
            let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.add_project(&root_path, name.as_deref())?
        };
        crate::acp_agents::export_shared_projects_file(&app_for_export);
        Ok::<_, String>(probe_project_dto(&record))
    })
    .await
    .map_err(|e| format!("Code project add task failed: {e}"))?
}

#[tauri::command]
pub async fn code_projects_remove<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
) -> Result<CodeOkDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    let app_for_export = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let ok = {
            let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove_project(&project_id)?
        };
        if ok {
            crate::acp_agents::export_shared_projects_file(&app_for_export);
        }
        Ok::<_, String>(CodeOkDto { ok })
    })
    .await
    .map_err(|e| format!("Code project remove task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_status<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
) -> Result<GitStatusDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        compute_git_status(&root)
    })
    .await
    .map_err(|e| format!("Git status task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_diff<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    file_path: String,
    staged: bool,
) -> Result<GitDiffDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        compute_git_diff(&root, &file_path, staged)
    })
    .await
    .map_err(|e| format!("Git diff task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_stage<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    paths: Vec<String>,
    unstage: bool,
) -> Result<GitStatusDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_stage_paths(&root, &paths, unstage)
    })
    .await
    .map_err(|e| format!("Git stage task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_discard<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    paths: Vec<String>,
) -> Result<CodeOkDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_discard_paths(&root, &paths)
    })
    .await
    .map_err(|e| format!("Git discard task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_commit<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    message: String,
) -> Result<GitCommitResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_commit_changes(&root, &message)
    })
    .await
    .map_err(|e| format!("Git commit task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_switch_branch<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    branch: String,
    create: bool,
) -> Result<GitBranchSwitchResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_switch_branch(&root, &branch, create)
    })
    .await
    .map_err(|e| format!("Git switch branch task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_checkpoint<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    action: Option<String>,
    label: Option<String>,
    stash_ref: Option<String>,
) -> Result<GitCheckpointResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_checkpoint_action(
            &root,
            action.as_deref(),
            label.as_deref(),
            stash_ref.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Git checkpoint task failed: {e}"))?
}

#[tauri::command]
pub async fn code_files_list<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    query: Option<String>,
    limit: Option<usize>,
    folders: Option<bool>,
) -> Result<CodeFilesListDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        Ok::<_, String>(list_project_files(
            &root,
            query.as_deref(),
            limit,
            folders.unwrap_or(false),
        ))
    })
    .await
    .map_err(|e| format!("Code files list task failed: {e}"))?
}

#[tauri::command]
pub async fn code_file_read<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    relative_path: String,
) -> Result<CodeFileContentDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        read_project_file(&root, &relative_path)
    })
    .await
    .map_err(|e| format!("Code file read task failed: {e}"))?
}

#[tauri::command]
pub async fn code_terminal_exec<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    command: String,
    cols: Option<u16>,
    rows: Option<u16>,
) -> Result<CodeTerminalExecDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        exec_terminal_command(&root, &command, cols, rows)
    })
    .await
    .map_err(|e| format!("Code terminal exec task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::vault_state_path;

    fn git_available() -> bool {
        Command::new("git")
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    fn run_git_ok(root: &Path, args: &[&str]) {
        let out = run_git_raw(root, args, false, 64 * 1024).expect("spawn git");
        assert_eq!(
            out.exit_code,
            0,
            "git {:?} failed: {}",
            args,
            git_error_message(args, &out)
        );
    }

    #[test]
    fn git_status_diff_stage_commit_branch_and_checkpoint_on_temp_repo() {
        if !git_available() {
            return;
        }
        let cfg_dir = tempfile::tempdir().unwrap();
        let state_file = vault_state_path(cfg_dir.path());
        let repo_dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(repo_dir.path()).unwrap();

        run_git_ok(&root, &["init"]);
        run_git_ok(&root, &["config", "user.name", "Brulion Test"]);
        run_git_ok(&root, &["config", "user.email", "test@brulion.local"]);
        run_git_ok(&root, &["config", "commit.gpgsign", "false"]);

        fs::write(root.join("README.md"), "line 1\nline 2\n").unwrap();
        run_git_ok(&root, &["add", "--", "README.md"]);
        run_git_ok(&root, &["commit", "-m", "Initial commit"]);

        let mut state = CodeModeState::with_state_path(Some(state_file));
        let added = state
            .add_project(&root.to_string_lossy(), Some("Demo Repo"))
            .unwrap();
        assert_eq!(added.name, "Demo Repo");

        let dto = probe_project_dto(&added);
        assert!(dto.is_git_repo);
        assert!(!dto.current_branch.is_empty());
        assert_eq!(dto.dirty_count, 0);

        // Edit tracked file and create an untracked file.
        fs::write(root.join("README.md"), "line 1\nline 2 updated\nline 3\n").unwrap();
        fs::write(root.join("notes.rs"), "fn main() {}\n").unwrap();

        let status = compute_git_status(&root).unwrap();
        assert!(status.is_git_repo);
        assert_eq!(status.unstaged.len(), 1);
        assert_eq!(status.unstaged[0].path, "README.md");
        assert_eq!(status.untracked.len(), 1);
        assert_eq!(status.untracked[0].path, "notes.rs");
        assert_eq!(status.recent_commits.len(), 1);
        assert_eq!(status.recent_commits[0].subject, "Initial commit");
        assert!(!status.worktrees.is_empty());

        // Inspect unified diff & hunks for modified file.
        let diff = compute_git_diff(&root, "README.md", false).unwrap();
        assert!(!diff.is_binary);
        assert_eq!(diff.hunks.len(), 1);
        assert!(
            diff.hunks[0]
                .lines
                .iter()
                .any(|l| l.kind == "add" && l.text.contains("line 2 updated"))
        );

        // Inspect diff preview for untracked file.
        let untracked_diff = compute_git_diff(&root, "notes.rs", false).unwrap();
        assert!(!untracked_diff.is_binary);
        assert_eq!(untracked_diff.hunks.len(), 1);
        assert_eq!(untracked_diff.hunks[0].lines[0].kind, "add");

        // Stage both files, inspect staged diff, then unstage one and discard its edits.
        let after_stage = git_stage_paths(
            &root,
            &["README.md".to_owned(), "notes.rs".to_owned()],
            false,
        )
        .unwrap();
        assert_eq!(after_stage.staged.len(), 2);
        assert!(after_stage.unstaged.is_empty());

        let staged_diff = compute_git_diff(&root, "README.md", true).unwrap();
        assert_eq!(staged_diff.hunks.len(), 1);

        let notes_path = "notes.rs".to_owned();
        let after_unstage =
            git_stage_paths(&root, std::slice::from_ref(&notes_path), true).unwrap();
        assert_eq!(after_unstage.staged.len(), 1);
        assert_eq!(after_unstage.untracked.len(), 1);

        // Commit staged README.md.
        let committed = git_commit_changes(&root, "Update README").unwrap();
        assert!(committed.ok);
        assert!(!committed.commit_sha.is_empty());
        assert_eq!(committed.summary, "Update README");

        // Switch to a new branch.
        let switched = git_switch_branch(&root, "feat/code-mode", true).unwrap();
        assert!(switched.ok);
        assert_eq!(switched.branch, "feat/code-mode");

        // Reject unsafe branch names.
        assert!(git_switch_branch(&root, "--orphan", false).is_err());

        // Make a dirty edit and an untracked file, discard both cleanly.
        fs::write(root.join("README.md"), "temporary edit\n").unwrap();
        fs::write(root.join("untracked_discard.txt"), "remove me\n").unwrap();
        let discarded = git_discard_paths(
            &root,
            &["README.md".to_owned(), "untracked_discard.txt".to_owned()],
        )
        .unwrap();
        assert!(discarded.ok);
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "line 1\nline 2 updated\nline 3\n"
        );
        assert!(
            !root.join("untracked_discard.txt").exists(),
            "git_discard_paths must remove untracked files cleanly"
        );

        // Creating a checkpoint must be NON-DESTRUCTIVE (working tree edits stay intact!).
        fs::write(root.join("README.md"), "checkpointed content\n").unwrap();
        let created_cp =
            git_checkpoint_action(&root, Some("create"), Some("before-refactor"), None).unwrap();
        assert!(created_cp.ok);
        assert_eq!(created_cp.checkpoints.len(), 1);
        assert!(
            created_cp.checkpoints[0]
                .stash_ref
                .starts_with(CHECKPOINT_REF_PREFIX),
            "expected refs/brulion/checkpoints/ ref, got {}",
            created_cp.checkpoints[0].stash_ref
        );
        assert!(
            created_cp.checkpoints[0]
                .message
                .contains("before-refactor")
        );
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "checkpointed content\n",
            "checkpoint create must NOT wipe the working tree"
        );

        // Discard back to HEAD, then restore from the non-destructive checkpoint ref.
        git_discard_paths(&root, &["README.md".to_owned()]).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "line 1\nline 2 updated\nline 3\n"
        );

        let applied_cp = git_checkpoint_action(
            &root,
            Some("apply"),
            None,
            Some(&created_cp.checkpoints[0].stash_ref),
        )
        .unwrap();
        assert!(applied_cp.ok);
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "checkpointed content\n"
        );

        // Removing project from registry never deletes files on disk.
        assert!(state.remove_project(&added.id).unwrap());
        assert!(root.join("README.md").exists());
    }

    #[test]
    fn git_path_operations_treat_glob_metacharacters_literally() {
        if !git_available() {
            return;
        }
        let repo_dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(repo_dir.path()).unwrap();

        run_git_ok(&root, &["init"]);
        run_git_ok(&root, &["config", "user.name", "Brulion Test"]);
        run_git_ok(&root, &["config", "user.email", "test@brulion.local"]);
        run_git_ok(&root, &["config", "commit.gpgsign", "false"]);

        fs::create_dir_all(root.join("pages")).unwrap();
        let bracket_rel = "pages/[id].tsx";
        let sibling_rel = "pages/i.tsx";
        let bracket_orig = "export default function IdPage() { return 'orig-id'; }\n";
        let sibling_orig = "export default function IPage() { return 'orig-i'; }\n";
        fs::write(root.join(bracket_rel), bracket_orig).unwrap();
        fs::write(root.join(sibling_rel), sibling_orig).unwrap();

        // 1. Before HEAD exists: staging `pages/[id].tsx` must not stage `pages/i.tsx`, and
        // unstaging `pages/[id].tsx` (via `rm --cached`) must not unstage `pages/i.tsx`.
        let staged_one = git_stage_paths(&root, &[bracket_rel.to_owned()], false).unwrap();
        assert!(staged_one.staged.iter().any(|f| f.path == bracket_rel));
        assert!(
            !staged_one.staged.iter().any(|f| f.path == sibling_rel),
            "staging pages/[id].tsx must not glob-match pages/i.tsx"
        );

        let staged_both = git_stage_paths(&root, &[sibling_rel.to_owned()], false).unwrap();
        assert!(staged_both.staged.iter().any(|f| f.path == bracket_rel));
        assert!(staged_both.staged.iter().any(|f| f.path == sibling_rel));

        let unstaged_one_no_head = git_stage_paths(&root, &[bracket_rel.to_owned()], true).unwrap();
        assert!(
            !unstaged_one_no_head
                .staged
                .iter()
                .any(|f| f.path == bracket_rel)
        );
        assert!(
            unstaged_one_no_head
                .staged
                .iter()
                .any(|f| f.path == sibling_rel),
            "unstaging pages/[id].tsx without HEAD must not unstage pages/i.tsx"
        );

        // Commit both files as baseline.
        git_stage_paths(&root, &[bracket_rel.to_owned()], false).unwrap();
        git_commit_changes(&root, "Seed dynamic route and sibling file").unwrap();

        // Modify both files.
        let bracket_edited = "export default function IdPage() { return 'edited-id-żółć'; }\n";
        let sibling_edited =
            "export default function IPage() { return 'ważna niezapisana praca'; }\n";
        fs::write(root.join(bracket_rel), bracket_edited).unwrap();
        fs::write(root.join(sibling_rel), sibling_edited).unwrap();

        // 2. Diffing `pages/[id].tsx` must not include `pages/i.tsx`.
        let diff = compute_git_diff(&root, bracket_rel, false).unwrap();
        assert!(diff.raw_diff.contains("pages/[id].tsx"));
        assert!(
            !diff.raw_diff.contains("pages/i.tsx"),
            "diff for pages/[id].tsx must not match pages/i.tsx: {}",
            diff.raw_diff
        );

        // 3. Staging `pages/[id].tsx` must leave `pages/i.tsx` unstaged.
        let after_stage = git_stage_paths(&root, &[bracket_rel.to_owned()], false).unwrap();
        assert!(after_stage.staged.iter().any(|f| f.path == bracket_rel));
        assert!(
            !after_stage.staged.iter().any(|f| f.path == sibling_rel),
            "staging pages/[id].tsx must not stage pages/i.tsx"
        );
        assert!(after_stage.unstaged.iter().any(|f| f.path == sibling_rel));

        // 4. With both staged, unstaging `pages/[id].tsx` (via `restore --staged`) must leave
        // `pages/i.tsx` staged.
        git_stage_paths(&root, &[sibling_rel.to_owned()], false).unwrap();
        let after_unstage = git_stage_paths(&root, &[bracket_rel.to_owned()], true).unwrap();
        assert!(!after_unstage.staged.iter().any(|f| f.path == bracket_rel));
        assert!(
            after_unstage.staged.iter().any(|f| f.path == sibling_rel),
            "unstaging pages/[id].tsx must not unstage pages/i.tsx"
        );

        // 5. Unstage `pages/i.tsx` so both have unstaged working-tree edits, then discard ONLY
        // `pages/[id].tsx` — `pages/i.tsx` edits must remain intact on disk.
        git_stage_paths(&root, &[sibling_rel.to_owned()], true).unwrap();
        git_discard_paths(&root, &[bracket_rel.to_owned()]).unwrap();
        assert_eq!(
            fs::read_to_string(root.join(bracket_rel)).unwrap(),
            bracket_orig,
            "pages/[id].tsx should be restored to HEAD"
        );
        assert_eq!(
            fs::read_to_string(root.join(sibling_rel)).unwrap(),
            sibling_edited,
            "discarding pages/[id].tsx must never overwrite uncommitted edits in pages/i.tsx"
        );

        // 6. Discarding an untracked glob-like file must also leave matching siblings untouched.
        let untracked_bracket = "pages/[slug].tsx";
        let sibling_s = "pages/s.tsx";
        fs::write(root.join(untracked_bracket), "// untracked bracket\n").unwrap();
        fs::write(root.join(sibling_s), "// keep untracked s\n").unwrap();
        let untracked_diff = compute_git_diff(&root, untracked_bracket, false).unwrap();
        assert!(untracked_diff.raw_diff.contains("pages/[slug].tsx"));
        assert!(!untracked_diff.raw_diff.contains("pages/s.tsx"));
        git_discard_paths(&root, &[untracked_bracket.to_owned()]).unwrap();
        assert!(!root.join(untracked_bracket).exists());
        assert_eq!(
            fs::read_to_string(root.join(sibling_s)).unwrap(),
            "// keep untracked s\n"
        );
    }

    #[test]
    fn compute_git_diff_handles_large_modified_and_untracked_files_with_truncation_flag() {
        if !git_available() {
            return;
        }
        let repo_dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(repo_dir.path()).unwrap();

        run_git_ok(&root, &["init"]);
        run_git_ok(&root, &["config", "user.name", "Brulion Test"]);
        run_git_ok(&root, &["config", "user.email", "test@brulion.local"]);
        run_git_ok(&root, &["config", "commit.gpgsign", "false"]);

        // Seed a small file and a >350 KiB tracked file with Polish UTF-8 characters.
        fs::write(root.join("small.txt"), "hello\nworld\n").unwrap();
        let mut original_big = String::with_capacity(380 * 1024);
        for i in 0..6_000 {
            original_big.push_str(&format!(
                "linia-{i:05}: zażółć gęślą jaźń — oryginalna treść pliku\n"
            ));
        }
        assert!(original_big.len() > 350 * 1024);
        fs::write(root.join("big.txt"), &original_big).unwrap();
        run_git_ok(&root, &["add", "--", "small.txt", "big.txt"]);
        run_git_ok(&root, &["commit", "-m", "Seed small and large files"]);

        // Small diff must not be flagged as truncated.
        fs::write(root.join("small.txt"), "hello\nbrulion\n").unwrap();
        let small_diff = compute_git_diff(&root, "small.txt", false).unwrap();
        assert!(!small_diff.truncated);
        assert!(!small_diff.is_binary);
        assert_eq!(small_diff.hunks.len(), 1);

        // Modify the >350 KiB tracked file into one huge hunk exceeding MAX_DIFF_PREVIEW_BYTES.
        let mut modified_big = String::with_capacity(380 * 1024);
        for i in 0..6_000 {
            modified_big.push_str(&format!(
                "linia-{i:05}: zmieniona zażółć gęślą jaźń — zaktualizowany wiersz\n"
            ));
        }
        fs::write(root.join("big.txt"), &modified_big).unwrap();

        let big_diff = compute_git_diff(&root, "big.txt", false).unwrap();
        assert!(
            big_diff.truncated,
            "diff exceeding MAX_DIFF_PREVIEW_BYTES must set truncated = true"
        );
        assert!(!big_diff.is_binary);
        assert!(
            !big_diff.hunks.is_empty(),
            "large truncated diff must still produce non-empty hunks"
        );
        assert!(
            !big_diff.hunks[0].lines.is_empty(),
            "truncated hunk must preserve valid diff lines up to the cap"
        );
        assert!(
            big_diff.raw_diff.ends_with('\n'),
            "truncated diff should end cleanly on a line boundary"
        );
        assert!(big_diff.raw_diff.len() <= MAX_DIFF_PREVIEW_BYTES);

        // Also check staged diff on the >350 KiB file.
        run_git_ok(&root, &["add", "--", "big.txt"]);
        let staged_big = compute_git_diff(&root, "big.txt", true).unwrap();
        assert!(staged_big.truncated);
        assert!(!staged_big.hunks.is_empty());

        // Untracked >350 KiB file must also succeed with non-empty hunks and truncated = true.
        fs::write(root.join("untracked_big.txt"), &modified_big).unwrap();
        let untracked_big = compute_git_diff(&root, "untracked_big.txt", false).unwrap();
        assert!(
            untracked_big.truncated,
            "untracked file > MAX_DIFF_PREVIEW_BYTES must set truncated = true"
        );
        assert!(!untracked_big.is_binary);
        assert_eq!(untracked_big.hunks.len(), 1);
        assert!(!untracked_big.hunks[0].lines.is_empty());
        assert!(
            untracked_big.hunks[0]
                .lines
                .iter()
                .all(|l| l.kind == "add" && !l.text.contains('\u{FFFD}'))
        );

        // Small untracked file has truncated = false.
        fs::write(root.join("untracked_small.txt"), "one\ntwo\n").unwrap();
        let untracked_small = compute_git_diff(&root, "untracked_small.txt", false).unwrap();
        assert!(!untracked_small.truncated);
        assert_eq!(untracked_small.hunks.len(), 1);
        assert_eq!(untracked_small.hunks[0].lines.len(), 2);

        // Verify JSON serialization uses camelCase `"truncated"`.
        let serialized = serde_json::to_value(&big_diff).unwrap();
        assert_eq!(serialized["truncated"], serde_json::json!(true));
    }

    #[test]
    fn code_files_list_and_path_traversal_rejection() {
        let parent_dir = tempfile::tempdir().unwrap();
        let project_dir = parent_dir.path().join("workspace");
        let outside_file = parent_dir.path().join("outside-secret.txt");
        fs::create_dir_all(project_dir.join("src")).unwrap();
        fs::create_dir_all(project_dir.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(project_dir.join("target/debug")).unwrap();

        fs::write(&outside_file, "top secret").unwrap();
        fs::write(
            project_dir.join("src/main.rs"),
            "fn main() {\n    println!(\"hi\");\n}\n",
        )
        .unwrap();
        fs::write(project_dir.join("src/Żółw.md"), "# Żółw\n").unwrap();
        fs::write(project_dir.join("node_modules/pkg/index.js"), "ignored").unwrap();
        fs::write(project_dir.join("target/debug/out.txt"), "ignored").unwrap();

        let canonical_root = fs::canonicalize(&project_dir).unwrap();

        let listed = list_project_files(&canonical_root, None, Some(50), false);
        assert_eq!(listed.total_count, 2);
        let paths: Vec<&str> = listed.files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"src/main.rs"));
        assert!(paths.contains(&"src/Żółw.md"));
        assert!(!paths.iter().any(|p| p.contains("node_modules")));
        assert!(!paths.iter().any(|p| p.contains("target")));

        // `@file` fuzzy autocomplete with Polish diacritic folding.
        let filtered = list_project_files(&canonical_root, Some("@zolw"), Some(10), false);
        assert_eq!(filtered.files.len(), 1);
        assert_eq!(filtered.files[0].path, "src/Żółw.md");
        assert_eq!(filtered.files[0].language, "markdown");

        // Safe UTF-8 file read inside root succeeds.
        let content = read_project_file(&canonical_root, "src/main.rs").unwrap();
        assert_eq!(content.relative_path, "src/main.rs");
        assert_eq!(content.language, "rust");
        assert_eq!(content.line_count, 3);
        assert!(!content.truncated);
        assert!(content.content.contains("println!"));

        // Traversal and escape paths are strictly rejected.
        for bad in [
            "../outside-secret.txt",
            "src/../../outside-secret.txt",
            "/etc/passwd",
            ".git/config",
            "src\\main.rs",
            "",
        ] {
            assert!(
                read_project_file(&canonical_root, bad).is_err(),
                "expected traversal rejection for {bad:?}"
            );
            assert!(
                validate_repo_relative_path(bad).is_err(),
                "expected validate_repo_relative_path rejection for {bad:?}"
            );
        }

        // Symlink pointing outside project root must also be rejected after canonicalization.
        #[cfg(unix)]
        {
            let link_path = project_dir.join("escape-link.txt");
            if std::os::unix::fs::symlink(&outside_file, &link_path).is_ok() {
                let err = read_project_file(&canonical_root, "escape-link.txt").unwrap_err();
                assert!(err.starts_with("EACCES:"), "unexpected error: {err}");
            }
        }
    }

    #[test]
    fn code_files_list_offers_folders_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        fs::create_dir_all(root.join("Żółwie/małe")).unwrap();
        fs::write(root.join("Żółwie/małe/żuk.md"), "x").unwrap();

        let with = list_project_files(&root, Some("zolwie"), Some(8), true);
        let folder = with
            .files
            .iter()
            .find(|f| f.path == "Żółwie")
            .expect("the folder is offered");
        assert!(folder.is_folder);
        assert_eq!((folder.size_bytes, folder.language.as_str()), (0, ""));
        let file = with
            .files
            .iter()
            .find(|f| f.path == "Żółwie/małe/żuk.md")
            .expect("the file is offered");
        assert!(!file.is_folder);

        let without = list_project_files(&root, Some("zolwie"), Some(8), false);
        assert_eq!(without.files.len(), 1);
        assert!(!without.files[0].is_folder);
        assert_eq!(
            serde_json::to_value(folder).unwrap()["isFolder"],
            serde_json::json!(true)
        );
    }

    #[test]
    fn a_messages_mentions_name_existing_files_of_the_folder_only() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("projekt");
        fs::create_dir_all(folder.join("docs/Zażółć gęślą")).unwrap();
        fs::write(folder.join("docs/Zażółć gęślą/jaźń.md"), "x").unwrap();
        fs::write(folder.join("main.rs"), "x").unwrap();
        fs::write(dir.path().join("secret.txt"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("secret.txt"), folder.join("link.txt")).unwrap();

        let names = |message: &str, max: usize| mentioned_project_files(&folder, message, max);
        assert_eq!(
            names(
                "Zobacz @\"docs/Zażółć gęślą/jaźń.md\" i (@main.rs), potem @./main.rs. \
                 Pomiń @docs/ @nie-ma.rs @../secret.txt @link.txt ala@main.rs",
                10
            ),
            ["docs/Zażółć gęślą/jaźń.md", "main.rs"]
        );
        assert_eq!(
            names("@main.rs @\"docs/Zażółć gęślą/jaźń.md\"", 1),
            ["main.rs"]
        );
        // Quotes made typographic by the keyboard, one of them or both; a name with its own.
        fs::write(folder.join("docs/spis „żółwi”.md"), "x").unwrap();
        for text in [
            "wyjaśnij @\"docs/Zażółć gęślą/jaźń.md” bez @.env i \"reszty\"",
            "wyjaśnij @„docs/Zażółć gęślą/jaźń.md”, potem",
            "explain @“docs/Zażółć gęślą/jaźń.md” now",
        ] {
            assert_eq!(names(text, 10), ["docs/Zażółć gęślą/jaźń.md"], "{text}");
        }
        assert_eq!(
            names("@\"docs/spis „żółwi”.md\"", 10),
            ["docs/spis „żółwi”.md"]
        );
        assert!(names("bez wzmianek", 10).is_empty());
        assert!(mentioned_project_files(&dir.path().join("brak"), "@main.rs", 10).is_empty());
    }

    /// What "@" offers of `root` (files only), sorted.
    fn offered(root: &Path) -> Vec<String> {
        let mut paths: Vec<String> = list_project_files(root, None, Some(100), true)
            .files
            .into_iter()
            .filter(|f| !f.is_folder)
            .map(|f| f.path)
            .collect();
        paths.sort();
        paths
    }

    #[test]
    fn a_message_never_links_what_git_ignores() {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        run_git_ok(&root, &["init"]);
        fs::create_dir_all(root.join("sekrety")).unwrap();
        fs::create_dir_all(root.join("źródła")).unwrap();
        fs::write(root.join(".gitignore"), ".env\nsekrety/\n").unwrap();
        fs::write(root.join(".env"), "KLUCZ=1").unwrap();
        fs::write(root.join("sekrety/hasło.txt"), "x").unwrap();
        fs::write(root.join("źródła/żółw.rs"), "x").unwrap();
        fs::write(root.join("nowy.md"), "x").unwrap();
        run_git_ok(&root, &["add", "źródła/żółw.rs", ".gitignore"]);

        let message = "Nie ruszaj @.env ani @sekrety/hasło.txt; popraw @źródła/żółw.rs, \
                       @źródła i @nowy.md";
        assert_eq!(
            mentioned_project_files(&root, message, 10),
            ["źródła/żółw.rs", "nowy.md"]
        );
        assert_eq!(offered(&root), [".gitignore", "nowy.md", "źródła/żółw.rs"]);

        // A listed link to an ignored file is a way to it.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join(".env"), root.join("ustawienia")).unwrap();
            assert!(offered(&root).contains(&"ustawienia".to_owned()));
            assert!(mentioned_project_files(&root, "@ustawienia", 10).is_empty());
        }
    }

    #[test]
    fn a_folder_without_git_offers_and_links_no_secrets() {
        // A scratch thread's folder: nothing says there what to leave out.
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        fs::create_dir_all(root.join("node_modules")).unwrap();
        for name in [
            ".env",
            ".env.local",
            "Klucz.PEM",
            "id_ed25519",
            "sklep.keystore",
            "node_modules/a.js",
            "id_ed25519.pub",
            "klucze.md",
            "plan.md",
        ] {
            fs::write(root.join(name), "x").unwrap();
        }
        let expected = ["id_ed25519.pub", "klucze.md", "plan.md"];
        assert_eq!(offered(&root), expected);
        assert_eq!(
            mentioned_project_files(
                &root,
                "@.env @.env.local @Klucz.PEM @id_ed25519 @sklep.keystore @node_modules/a.js \
                 @id_ed25519.pub @klucze.md @plan.md",
                10
            ),
            expected
        );
    }

    #[test]
    fn a_cut_file_list_drops_its_last_path() {
        let listing = "a.rs\0źródła/żółw.rs\0źródła/żó".as_bytes();
        assert_eq!(listed_paths(listing, true), ["a.rs", "źródła/żółw.rs"]);
        assert_eq!(listed_paths(b"a.rs\0b.rs\0", true), ["a.rs", "b.rs"]);
        assert_eq!(listed_paths(b"a.rs\0b.rs", false), ["a.rs", "b.rs"]);
        assert!(listed_paths(b"half a pa", true).is_empty());
    }

    #[test]
    fn a_projects_index_is_kept_for_the_next_keys() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.md"), "x").unwrap();
        let recent = RecentIndex(Mutex::new(None));
        let first = recent.get(dir.path(), false);
        fs::write(dir.path().join("b.md"), "x").unwrap();
        assert!(Arc::ptr_eq(&first, &recent.get(dir.path(), false)));
        // Asked for anew, for another project, or later: built again.
        let anew = recent.get(dir.path(), true);
        assert!(anew.files.contains("b.md"));
        assert_eq!(recent.get(other.path(), false).files.file_count(), 0);
        assert!(!Arc::ptr_eq(&anew, &recent.get(dir.path(), false)));
        if let Some((_, built, _)) = recent.0.lock().unwrap().as_mut() {
            *built = built.checked_sub(INDEX_KEPT_FOR).unwrap();
        }
        fs::write(dir.path().join("c.md"), "x").unwrap();
        assert!(recent.get(dir.path(), false).files.contains("c.md"));
    }

    #[test]
    fn terminal_exec_parses_ansi_through_brulion_term() {
        let decoded = render_ansi_output_lines(
            "\x1b[1;32mzażółć\x1b[0m \x1b[31merror\x1b[0m\nsecond line\n".as_bytes(),
            80,
            24,
        );
        assert_eq!(
            decoded,
            vec!["zażółć error".to_owned(), "second line".to_owned()]
        );
        assert!(decoded.iter().all(|line| !line.contains('\x1b')));

        // Progress bar carriage return overwrites cleanly on the terminal screen.
        let progress = render_ansi_output_lines(b"10%\r50%\r100%\n", 80, 24);
        assert_eq!(progress, vec!["100%".to_owned()]);

        // Real process execution in a temp directory on Unix decodes ANSI via brulion-term.
        #[cfg(unix)]
        {
            let dir = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(dir.path()).unwrap();
            let res = exec_terminal_command(
                &root,
                "printf '\\033[32mhello-ansi\\033[0m\\nline-two\\n'",
                Some(80),
                Some(24),
            )
            .unwrap();
            assert_eq!(res.exit_code, 0);
            assert!(!res.truncated);
            assert_eq!(
                res.output_lines,
                vec!["hello-ansi".to_owned(), "line-two".to_owned()]
            );
            assert!(res.output_lines.iter().all(|l| !l.contains('\x1b')));
        }
    }

    #[test]
    fn validate_repo_relative_path_and_stash_ref_enforce_strict_hygiene() {
        // Valid relative paths including Polish diacritics and dynamic-route brackets.
        assert_eq!(
            validate_repo_relative_path("  src/Żółć/gęślą_jaźń.rs  ").unwrap(),
            "src/Żółć/gęślą_jaźń.rs"
        );
        assert_eq!(
            validate_repo_relative_path("./pages/[id].tsx").unwrap(),
            "pages/[id].tsx"
        );

        for bad in [
            "",
            "   ",
            "src/\0evil.rs",
            "src\\windows\\sep.rs",
            "../escape.rs",
            "src/../../escape.rs",
            "/etc/passwd",
            ".git",
            ".git/config",
            "sub/.git/HEAD",
        ] {
            assert!(
                validate_repo_relative_path(bad).is_err(),
                "expected validate_repo_relative_path to reject {bad:?}"
            );
        }

        // Safe checkpoint / stash refs.
        assert!(is_safe_stash_ref(
            "refs/brulion/checkpoints/cp-1700000_ab.1"
        ));
        assert!(is_safe_stash_ref("stash@{0}"));
        assert!(is_safe_stash_ref("stash@{123456}"));
        assert!(is_safe_stash_ref("abcdef0"));
        assert!(is_safe_stash_ref(
            "0123456789abcdef0123456789abcdef01234567"
        ));

        for bad_ref in [
            "",
            "-flag",
            "--exec=sh",
            "refs/brulion/checkpoints/",
            "refs/brulion/checkpoints/a..b",
            "refs/brulion/checkpoints/żółć",
            "refs/brulion/checkpoints/id;rm",
            "stash@{}",
            "stash@{1234567}",
            "stash@{abc}",
            "abc123",
            "zzzzzzz",
            "HEAD",
        ] {
            assert!(
                !is_safe_stash_ref(bad_ref),
                "expected is_safe_stash_ref to reject {bad_ref:?}"
            );
        }
    }

    #[test]
    fn utf8_truncation_and_untracked_diff_synthesis_preserve_polish_content() {
        // Empty stays empty.
        let mut empty = Vec::new();
        trim_incomplete_utf8_tail(&mut empty);
        assert!(empty.is_empty());

        // Cut mid 2-byte Polish character `ż` (0xC5 0xBC) -> drops lone lead byte cleanly.
        let polish = "zaż";
        let mut cut_polish = polish.as_bytes()[..3].to_vec();
        trim_incomplete_utf8_tail(&mut cut_polish);
        assert_eq!(std::str::from_utf8(&cut_polish).unwrap(), "za");

        // Cut mid 4-byte emoji -> drops partial sequence cleanly.
        let emoji = "a🙂";
        let mut cut_emoji = emoji.as_bytes()[..3].to_vec();
        trim_incomplete_utf8_tail(&mut cut_emoji);
        assert_eq!(std::str::from_utf8(&cut_emoji).unwrap(), "a");

        // `truncate_text_at_line_boundary` cuts multiline at last LF and single line at UTF-8 boundary.
        let mut multiline = "pierwsza żółć\ndruga ucięta".as_bytes().to_vec();
        truncate_text_at_line_boundary(&mut multiline);
        assert_eq!(std::str::from_utf8(&multiline).unwrap(), "pierwsza żółć\n");

        let mut single_cut = "gęślą".as_bytes()[..2].to_vec();
        truncate_text_at_line_boundary(&mut single_cut);
        assert_eq!(std::str::from_utf8(&single_cut).unwrap(), "g");

        // `truncate_diff_at_line_boundary` trims hunk body at newline or finishes first cut line with LF.
        let mut diff_body = b"diff --git a/a.rs b/a.rs\n@@ -1,2 +1,2 @@\n+ok\n+partial".to_vec();
        truncate_diff_at_line_boundary(&mut diff_body);
        assert_eq!(
            std::str::from_utf8(&diff_body).unwrap(),
            "diff --git a/a.rs b/a.rs\n@@ -1,2 +1,2 @@\n+ok\n"
        );

        let mut diff_first_line =
            "diff --git a/a.rs b/a.rs\n@@ -0,0 +1,1 @@\n+zaż".as_bytes()[..46].to_vec();
        truncate_diff_at_line_boundary(&mut diff_first_line);
        assert!(std::str::from_utf8(&diff_first_line).is_ok());
        assert!(diff_first_line.ends_with(b"\n"));

        // `synthesize_untracked_diff`: empty, trailing LF, no LF (untruncated vs truncated).
        let empty_diff =
            String::from_utf8(synthesize_untracked_diff("pusty.md", b"", false)).unwrap();
        assert!(empty_diff.contains("new file mode 100644"));
        assert!(!empty_diff.contains("@@"));

        let no_lf = String::from_utf8(synthesize_untracked_diff(
            "notatki/żółć.md",
            "Zażółć gęślą jaźń".as_bytes(),
            false,
        ))
        .unwrap();
        assert!(no_lf.contains("@@ -0,0 +1,1 @@"));
        assert!(no_lf.contains("+Zażółć gęślą jaźń\n"));
        assert!(no_lf.contains("\\ No newline at end of file\n"));

        let no_lf_trunc = String::from_utf8(synthesize_untracked_diff(
            "notatki/żółć.md",
            "Zażółć".as_bytes(),
            true,
        ))
        .unwrap();
        assert!(!no_lf_trunc.contains("\\ No newline at end of file"));
    }

    #[test]
    fn project_registry_slugs_lookup_and_validation_handle_polish_dirs_and_errors() {
        let base = tempfile::tempdir().unwrap();
        let cfg_dir = tempfile::tempdir().unwrap();
        let state_file = vault_state_path(cfg_dir.path());

        let dir_a = base.path().join("Projekt Żółć");
        let dir_b = base.path().join("Inny Katalog");
        let regular_file = base.path().join("plik.txt");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();
        fs::write(&regular_file, "treść").unwrap();

        let runtime = CodeModeRuntime::with_state_path(Some(state_file.clone()));
        let state_arc = runtime.state_arc();

        // Reject invalid root paths (empty, NUL, nonexistent, non-directory).
        {
            let mut st = state_arc.lock().unwrap();
            assert!(st.add_project("   ", None).is_err());
            assert!(st.add_project("/tmp/\0bad", None).is_err());
            assert!(
                st.add_project(&base.path().join("missing").to_string_lossy(), None)
                    .is_err()
            );
            let not_dir = st
                .add_project(&regular_file.to_string_lossy(), None)
                .unwrap_err();
            assert!(not_dir.starts_with("ENOTDIR:"), "unexpected: {not_dir}");

            // Add Polish directory deriving name automatically, then rename via duplicate add.
            let p1 = st.add_project(&dir_a.to_string_lossy(), None).unwrap();
            assert_eq!(p1.name, "Projekt Żółć");
            let p1_same = st.add_project(&dir_a.to_string_lossy(), None).unwrap();
            assert_eq!(p1_same.id, p1.id);

            // Second directory with colliding display name gets deduplicated slug in `host_projects()`.
            let p2 = st
                .add_project(&dir_b.to_string_lossy(), Some("Projekt Żółć"))
                .unwrap();
            assert_ne!(p2.id, p1.id);

            // `resolve_project_root` validates empty/unknown IDs and resolves registered ones.
            assert!(st.resolve_project_root("").is_err());
            assert!(st.resolve_project_root("proj_missing").is_err());
            assert_eq!(
                st.resolve_project_root(&p1.id).unwrap(),
                fs::canonicalize(&dir_a).unwrap()
            );
        }

        let host_projects = runtime.host_projects();
        assert_eq!(host_projects.len(), 2);
        assert_ne!(host_projects[0].id, host_projects[1].id);
        assert!(host_projects[1].id.ends_with("-2"));

        // Lookup works by slug, case-insensitive name, and local ID; rejects empty/unknown.
        assert!(runtime.find_project_by_slug_or_id("   ").is_none());
        assert!(runtime.find_project_by_slug_or_id("nie-istnieje").is_none());
        let found = runtime
            .find_project_by_slug_or_id(&host_projects[1].id)
            .expect("find by deduplicated slug");
        assert_eq!(found.0, "Projekt Żółć");

        // Reloading from disk preserves registered Polish projects.
        let reloaded = CodeModeState::with_state_path(Some(state_file));
        assert_eq!(reloaded.projects_snapshot().len(), 2);

        // Non-git folder status & file/command validation errors.
        let root_a = fs::canonicalize(&dir_a).unwrap();
        let non_git = compute_git_status(&root_a).unwrap();
        assert!(!non_git.is_git_repo);

        assert!(git_stage_paths(&root_a, &[], false).is_err());
        assert!(git_discard_paths(&root_a, &[]).is_err());
        assert!(git_commit_changes(&root_a, "   ").is_err());
        assert!(git_commit_changes(&root_a, "msg\0nul").is_err());
        assert!(git_commit_changes(&root_a, &"ą".repeat(MAX_COMMIT_MESSAGE_CHARS + 1)).is_err());
        assert!(git_checkpoint_action(&root_a, Some("bogus"), None, None).is_err());
        assert!(git_checkpoint_action(&root_a, Some("apply"), None, Some("--evil")).is_err());
        assert!(exec_terminal_command(&root_a, "   ", None, None).is_err());
        assert!(exec_terminal_command(&root_a, "echo\0hi", None, None).is_err());
        assert!(
            exec_terminal_command(
                &root_a,
                &"x".repeat(MAX_TERMINAL_COMMAND_CHARS + 1),
                None,
                None
            )
            .is_err()
        );

        // Directory and binary file reads return structured errors; Polish UTF-8 file reads cleanly.
        fs::create_dir_all(root_a.join("podkatalog")).unwrap();
        fs::write(root_a.join("dane.bin"), [0u8, 1, 2, 3, 255]).unwrap();
        fs::write(
            root_a.join("podkatalog/zażółć.md"),
            "# Tytuł\nGęślą jaźń ąćęłńóśźż\n",
        )
        .unwrap();

        assert!(
            read_project_file(&root_a, "podkatalog")
                .unwrap_err()
                .starts_with("EISDIR:")
        );
        assert!(
            read_project_file(&root_a, "dane.bin")
                .unwrap_err()
                .starts_with("EINVAL:")
        );
        let read_pl = read_project_file(&root_a, "podkatalog/zażółć.md").unwrap();
        assert_eq!(read_pl.line_count, 2);
        assert!(read_pl.content.contains("ąćęłńóśźż"));
    }

    #[test]
    fn bounded_reader_broken_pipe_error_formatting_and_skipped_dirs_behave_accurately() {
        let (buf, trunc) = read_bounded(std::io::Cursor::new("zażółć".as_bytes()), 16, true);
        assert_eq!(buf, "zażółć".as_bytes());
        assert!(!trunc);

        let (buf_cut, trunc_cut) =
            read_bounded(std::io::Cursor::new(b"0123456789".as_slice()), 4, true);
        assert_eq!(buf_cut, b"0123");
        assert!(trunc_cut);

        let base_out = BoundedCommandOutput {
            exit_code: 1,
            stdout: b"diff".to_vec(),
            stderr: b"write failure on standard output".to_vec(),
            stdout_truncated: true,
            truncated: true,
            timed_out: false,
            killed_by_sigpipe: false,
            duration_ms: 1,
        };
        assert!(is_broken_pipe_after_truncation(&base_out));
        let not_trunc = BoundedCommandOutput {
            stdout_truncated: false,
            ..base_out
        };
        assert!(!is_broken_pipe_after_truncation(&not_trunc));

        let timeout_out = BoundedCommandOutput {
            exit_code: 124,
            stdout: Vec::new(),
            stderr: Vec::new(),
            stdout_truncated: false,
            truncated: true,
            timed_out: true,
            killed_by_sigpipe: false,
            duration_ms: 20_000,
        };
        assert_eq!(
            git_error_message(&["diff"], &timeout_out),
            "git diff timed out"
        );

        let fallback_out = BoundedCommandOutput {
            timed_out: false,
            exit_code: 128,
            ..timeout_out
        };
        assert_eq!(
            git_error_message(&["status"], &fallback_out),
            "git status exited with code 128"
        );

        assert!(path_has_skipped_dir("node_modules/pkg/index.js"));
        assert!(path_has_skipped_dir("rust/target/debug/app"));
        assert!(!path_has_skipped_dir("src/node_modules"));
        assert!(!path_has_skipped_dir("src/żółć/main.rs"));
    }

    #[test]
    fn code_mode_state_heals_legacy_windows_verbatim_project_path() {
        let base = tempfile::tempdir().unwrap();
        let state_file = base.path().join("shell-state.json");
        fs::write(
            &state_file,
            r#"{
                "codeProjects": [
                    {
                        "id": "proj_nixos",
                        "name": "nixos",
                        "rootPath": "/?/C:/Users/Janusz/Desktop/nixos",
                        "addedAt": "2026-12-20 12:00"
                    }
                ]
            }"#,
        )
        .unwrap();

        let state = CodeModeState::with_state_path(Some(state_file));
        let projects = state.projects_snapshot();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].root_path, "C:/Users/Janusz/Desktop/nixos");

        // Direct calls with a corrupted Windows verbatim path also sanitize before canonicalize
        let err = canonicalize_existing_dir("/?/C:/Users/Janusz/Desktop/definitely-missing-nixos")
            .unwrap_err();
        assert!(
            err.contains("(C:/Users/Janusz/Desktop/definitely-missing-nixos)"),
            "expected sanitized path in error, got: {err}"
        );
        assert!(
            !err.contains("/?/C:"),
            "corrupted /?/C: prefix leaked into error: {err}"
        );

        // Newly added projects never persist a verbatim prefix
        let dir = base.path().join("repo");
        fs::create_dir_all(&dir).unwrap();
        let mut live = CodeModeState::with_state_path(None);
        let added = live
            .add_project(&dir.to_string_lossy(), Some("nixos"))
            .unwrap();
        assert!(!added.root_path.starts_with("/?/"));
        assert!(!added.root_path.starts_with("//?/"));
        assert!(!added.root_path.starts_with(r"\\?\"));
    }
}
