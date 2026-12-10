//! Extended Code mode Git, Search, Syntax Highlighting, Worktrees/Clone, PR/AI drafting,
//! Code Threads (`brulion-codethreads`), Project Scripts, and IDE integration (Milestone 10A).
//!
//! Wires `brulion-app-code`, `brulion-codeai`, and `brulion-codethreads` into `src-tauri`
//! with `#![forbid(unsafe_code)]`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use brulion_app_code::diffrows::language_of;
use brulion_codeai::{
    BranchRange, commit_message as build_commit_request, pull_request as build_pr_request,
    pull_request_template_in, read_pull_request,
};
use brulion_codefiles::{CodeState, code_token_name, language_for_fence, lex_code_line};
use brulion_codethreads::{
    Facts as ThreadFacts, format_time as format_thread_time, parse_time as parse_thread_time,
    read_state as read_thread_state, section_name, section_of, set_never_auto_settle, settle,
    snooze, snooze_end, unsettle, wake,
};
use brulion_dates::Now as DatesNow;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};
use walkdir::WalkDir;

use crate::backend::AppBackend;
use crate::code_mode::{
    CodeModeRuntime, CodeOkDto, CodeProjectDto, GitStatusDto, compute_git_status,
    validate_repo_relative_path,
};

const MAX_GIT_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_CLONE_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_SEARCH_FILE_BYTES: u64 = 512 * 1024;
const MAX_SEARCH_FILES_SCANNED: usize = 3_000;
const MAX_HIGHLIGHT_BYTES: u64 = 512 * 1024;

// ---------------------------------------------------------------------------
// DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRemoteOpResultDto {
    pub ok: bool,
    pub op: String,
    pub output: String,
    pub status: GitStatusDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStashEntryDto {
    pub stash_ref: String,
    pub branch: String,
    pub message: String,
    pub date: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStashResultDto {
    pub ok: bool,
    pub message: String,
    pub stashes: Vec<GitStashEntryDto>,
    pub status: GitStatusDto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightTokenDto {
    pub start: usize,
    pub end: usize,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunkLineDto {
    /// `"context"`, `"add"`, `"del"`, or `"meta"`.
    pub kind: String,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tokens: Vec<HighlightTokenDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunkDto {
    pub index: usize,
    pub header: String,
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub raw_patch: String,
    pub lines: Vec<DiffHunkLineDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffBaseDto {
    pub file_path: String,
    pub base_ref: String,
    pub staged: bool,
    pub language: String,
    pub diff_text: String,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub hunks: Vec<DiffHunkDto>,
    pub branches: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorktreeEntryDto {
    pub path: String,
    pub head: String,
    pub branch: String,
    pub is_main: bool,
    pub bare: bool,
    pub detached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorktreesResultDto {
    pub ok: bool,
    pub message: String,
    pub worktrees: Vec<GitWorktreeEntryDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitPrItemDto {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    pub head_ref: String,
    pub base_ref: String,
    pub is_draft: bool,
    pub author: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitPrResultDto {
    pub ok: bool,
    pub action: String,
    pub message: String,
    pub url: Option<String>,
    pub drafted_title: Option<String>,
    pub drafted_body: Option<String>,
    pub drafted_commit: Option<String>,
    pub pull_requests: Vec<GitPrItemDto>,
    pub gh_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSearchMatchDto {
    pub path: String,
    pub line: usize,
    pub column: usize,
    pub length: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSearchResultDto {
    pub query: String,
    pub total_matches: usize,
    pub files_scanned: usize,
    pub truncated: bool,
    pub matches: Vec<CodeSearchMatchDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightedLineDto {
    pub line_number: usize,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tokens: Vec<HighlightTokenDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeHighlightedFileDto {
    pub path: String,
    pub language: String,
    pub total_lines: usize,
    pub truncated: bool,
    pub lines: Vec<HighlightedLineDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeThreadItemDto {
    pub path: String,
    pub title: String,
    pub project: String,
    /// `"pinned"`, `"active"`, `"snoozed"`, `"settled"`, or `"archived"`.
    pub section: String,
    pub settled_at: Option<String>,
    pub snoozed_until: Option<String>,
    pub never_auto_settle: bool,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeThreadsListDto {
    pub threads: Vec<CodeThreadItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeScriptEntryDto {
    pub id: String,
    pub name: String,
    pub command: String,
    /// `"project"` (editable in `.brulion/scripts.json`) or `"package.json"` / `"makefile"` (discovered).
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeScriptsResultDto {
    pub scripts: Vec<CodeScriptEntryDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeIdeOptionDto {
    pub id: String,
    pub label: String,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeOpenIdeResultDto {
    pub ok: bool,
    pub ide: String,
    pub message: String,
    pub available_ides: Vec<CodeIdeOptionDto>,
}

// ---------------------------------------------------------------------------
// Process helpers
// ---------------------------------------------------------------------------

struct CmdOutput {
    exit_code: i32,
    stdout: String,
    stderr: String,
}

fn run_cmd(
    program: &str,
    cwd: Option<&Path>,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    timeout: Duration,
) -> Result<CmdOutput, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start '{program}': {e}"))?;

    if let Some(input) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(input);
    }

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "Command '{program}' timed out after {}s",
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) => return Err(format!("Failed waiting for '{program}': {e}")),
        }
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed reading output of '{program}': {e}"))?;
    Ok(CmdOutput {
        exit_code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn validate_git_ref(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("EINVAL: Git ref must not be empty".to_owned());
    }
    if trimmed.starts_with('-')
        || trimmed.contains("..")
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(format!("EINVAL: unsafe Git ref '{trimmed}'"));
    }
    Ok(trimmed.to_owned())
}

fn validate_clone_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.contains('\0') {
        return Err("EINVAL: invalid repository URL".to_owned());
    }
    let allowed = trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("ssh://")
        || trimmed.starts_with("git@")
        || trimmed.starts_with("file://");
    if !allowed {
        return Err("EINVAL: repository URL must start with https://, ssh://, or git@".to_owned());
    }
    Ok(trimmed.to_owned())
}

fn highlight_single_line(
    language: &str,
    line: &str,
    state: &mut CodeState,
) -> Vec<HighlightTokenDto> {
    if language.is_empty() || line.is_empty() {
        return Vec::new();
    }
    let lexer = language_for_fence(language);
    if lexer.is_empty() {
        return Vec::new();
    }
    let spans = lex_code_line(&lexer, line, state);
    spans
        .into_iter()
        .filter_map(|sp| {
            let byte_end = sp.from.saturating_add(sp.length).min(line.len());
            if sp.from >= byte_end
                || !line.is_char_boundary(sp.from)
                || !line.is_char_boundary(byte_end)
            {
                return None;
            }
            let start = line[..sp.from].chars().count();
            let end = line[..byte_end].chars().count();
            Some(HighlightTokenDto {
                start,
                end,
                kind: code_token_name(sp.kind).to_owned(),
            })
        })
        .collect()
}

fn parse_hunk_header(header: &str) -> Option<(u32, u32, u32, u32)> {
    // @@ -12,7 +12,9 @@ ...
    let rest = header.strip_prefix("@@ ")?;
    let end = rest.find(" @@")?;
    let ranges = &rest[..end];
    let mut parts = ranges.split_whitespace();
    let old_part = parts.next()?.strip_prefix('-')?;
    let new_part = parts.next()?.strip_prefix('+')?;
    let parse_pair = |p: &str| -> Option<(u32, u32)> {
        if let Some((a, b)) = p.split_once(',') {
            Some((a.parse().ok()?, b.parse().ok()?))
        } else {
            Some((p.parse().ok()?, 1))
        }
    };
    let (os, oc) = parse_pair(old_part)?;
    let (ns, nc) = parse_pair(new_part)?;
    Some((os, oc, ns, nc))
}

// ---------------------------------------------------------------------------
// Core logic functions (testable without Tauri AppHandle)
// ---------------------------------------------------------------------------

pub fn git_remote_op_blocking(
    canonical_root: &Path,
    op: &str,
    remote: Option<&str>,
    branch: Option<&str>,
    set_upstream: bool,
) -> Result<GitRemoteOpResultDto, String> {
    let op_norm = op.trim().to_ascii_lowercase();
    let remote_name = remote
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_git_ref)
        .transpose()?
        .unwrap_or_else(|| "origin".to_owned());
    let branch_name = branch
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_git_ref)
        .transpose()?;

    let mut args: Vec<&str> = Vec::new();
    match op_norm.as_str() {
        "fetch" => {
            args.push("fetch");
            args.push("--prune");
            args.push(&remote_name);
        }
        "pull" => {
            args.push("pull");
            args.push("--ff-only");
            args.push(&remote_name);
            if let Some(ref b) = branch_name {
                args.push(b);
            }
        }
        "push" => {
            args.push("push");
            if set_upstream {
                args.push("-u");
            }
            args.push(&remote_name);
            if let Some(ref b) = branch_name {
                args.push(b);
            }
        }
        _ => {
            return Err(format!(
                "EINVAL: unknown git remote operation '{op}' (expected fetch, pull, or push)"
            ));
        }
    }

    let out = run_cmd("git", Some(canonical_root), &args, None, MAX_GIT_TIMEOUT)?;
    let combined = format!("{}\n{}", out.stdout.trim(), out.stderr.trim())
        .trim()
        .to_owned();
    let status = compute_git_status(canonical_root)?;
    if out.exit_code != 0 {
        return Ok(GitRemoteOpResultDto {
            ok: false,
            op: op_norm,
            output: if combined.is_empty() {
                format!("git exited with status {}", out.exit_code)
            } else {
                combined
            },
            status,
        });
    }

    Ok(GitRemoteOpResultDto {
        ok: true,
        op: op_norm,
        output: if combined.is_empty() {
            "Up to date".to_owned()
        } else {
            combined
        },
        status,
    })
}

pub fn git_stash_list(canonical_root: &Path) -> Result<Vec<GitStashEntryDto>, String> {
    let out = run_cmd(
        "git",
        Some(canonical_root),
        &["stash", "list", "--format=%gd%x1f%gs%x1f%cr"],
        None,
        MAX_GIT_TIMEOUT,
    )?;
    if out.exit_code != 0 {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for line in out.stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.split('\x1f');
        let stash_ref = parts.next().unwrap_or_default().trim().to_owned();
        let subject = parts.next().unwrap_or_default().trim().to_owned();
        let date = parts.next().unwrap_or_default().trim().to_owned();
        let (branch, message) = if let Some(rest) = subject.strip_prefix("On ") {
            if let Some((b, m)) = rest.split_once(": ") {
                (b.to_owned(), m.to_owned())
            } else {
                (String::new(), subject)
            }
        } else if let Some(rest) = subject.strip_prefix("WIP on ") {
            if let Some((b, m)) = rest.split_once(": ") {
                (b.to_owned(), m.to_owned())
            } else {
                (String::new(), subject)
            }
        } else {
            (String::new(), subject)
        };
        if !stash_ref.is_empty() {
            items.push(GitStashEntryDto {
                stash_ref,
                branch,
                message,
                date,
            });
        }
    }
    Ok(items)
}

pub fn git_stash_blocking(
    canonical_root: &Path,
    action: &str,
    message: Option<&str>,
    stash_ref: Option<&str>,
    include_untracked: bool,
) -> Result<GitStashResultDto, String> {
    let act = action.trim().to_ascii_lowercase();
    let mut msg_out = String::new();
    match act.as_str() {
        "list" => {}
        "push" => {
            let mut args = vec!["stash", "push"];
            if include_untracked {
                args.push("-u");
            }
            let cleaned_msg = message.map(str::trim).filter(|s| !s.is_empty());
            if let Some(m) = cleaned_msg {
                args.push("-m");
                args.push(m);
            }
            let out = run_cmd("git", Some(canonical_root), &args, None, MAX_GIT_TIMEOUT)?;
            if out.exit_code != 0 {
                return Err(format!(
                    "git stash push failed: {}",
                    out.stderr.trim().if_empty(&out.stdout)
                ));
            }
            msg_out = out.stdout.trim().to_owned();
        }
        "apply" | "pop" | "drop" => {
            let sref = stash_ref
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(validate_git_ref)
                .transpose()?
                .unwrap_or_else(|| "stash@{0}".to_owned());
            let out = run_cmd(
                "git",
                Some(canonical_root),
                &["stash", &act, &sref],
                None,
                MAX_GIT_TIMEOUT,
            )?;
            if out.exit_code != 0 {
                return Err(format!(
                    "git stash {act} failed: {}",
                    out.stderr.trim().if_empty(&out.stdout)
                ));
            }
            msg_out = format!("Stash {act}: {sref}");
        }
        _ => {
            return Err(format!(
                "EINVAL: unknown git stash action '{action}' (expected list, push, apply, pop, drop)"
            ));
        }
    }

    let stashes = git_stash_list(canonical_root)?;
    let status = compute_git_status(canonical_root)?;
    Ok(GitStashResultDto {
        ok: true,
        message: msg_out,
        stashes,
        status,
    })
}

pub fn git_diff_base_blocking(
    canonical_root: &Path,
    file_path: &str,
    base_ref: Option<&str>,
    staged: bool,
) -> Result<GitDiffBaseDto, String> {
    let rel = validate_repo_relative_path(file_path)?;
    let base_clean = base_ref
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_git_ref)
        .transpose()?;

    let mut args: Vec<&str> = vec!["diff", "--no-color", "-U3"];
    if let Some(ref base) = base_clean {
        args.push(base.as_str());
    } else if staged {
        args.push("--cached");
    }
    args.push("--");
    args.push(&rel);

    let out = run_cmd("git", Some(canonical_root), &args, None, MAX_GIT_TIMEOUT)?;
    let diff_text = out.stdout;
    let language = language_of(&rel);

    // Collect available branches/refs for base picker
    let mut branches = vec!["HEAD".to_owned()];
    if let Ok(br_out) = run_cmd(
        "git",
        Some(canonical_root),
        &[
            "for-each-ref",
            "--format=%(refname:short)",
            "refs/heads",
            "refs/remotes",
        ],
        None,
        Duration::from_secs(10),
    ) && br_out.exit_code == 0
    {
        for line in br_out.stdout.lines() {
            let b = line.trim();
            if !b.is_empty() && !b.ends_with("/HEAD") && !branches.iter().any(|x| x == b) {
                branches.push(b.to_owned());
            }
        }
    }

    // Parse unified diff headers and hunks with syntax tokens
    let mut file_headers: Vec<String> = Vec::new();
    let mut hunks: Vec<DiffHunkDto> = Vec::new();
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;

    let mut cur_header: Option<String> = None;
    let mut cur_meta = (0u32, 0u32, 0u32, 0u32);
    let mut cur_lines: Vec<DiffHunkLineDto> = Vec::new();
    let mut cur_raw: Vec<String> = Vec::new();
    let mut old_ln = 0u32;
    let mut new_ln = 0u32;

    let flush_hunk = |hunks: &mut Vec<DiffHunkDto>,
                      headers: &[String],
                      cur_header: &mut Option<String>,
                      cur_meta: (u32, u32, u32, u32),
                      cur_lines: &mut Vec<DiffHunkLineDto>,
                      cur_raw: &mut Vec<String>| {
        if let Some(hdr) = cur_header.take() {
            let mut patch_lines = headers.to_vec();
            patch_lines.push(hdr.clone());
            patch_lines.append(cur_raw);
            let mut raw_patch = patch_lines.join("\n");
            raw_patch.push('\n');
            hunks.push(DiffHunkDto {
                index: hunks.len(),
                header: hdr,
                old_start: cur_meta.0,
                old_count: cur_meta.1,
                new_start: cur_meta.2,
                new_count: cur_meta.3,
                raw_patch,
                lines: std::mem::take(cur_lines),
            });
        }
    };

    for raw_line in diff_text.lines() {
        if raw_line.starts_with("diff --git ")
            || raw_line.starts_with("index ")
            || raw_line.starts_with("--- ")
            || raw_line.starts_with("+++ ")
            || raw_line.starts_with("new file mode ")
            || raw_line.starts_with("deleted file mode ")
        {
            if cur_header.is_none() {
                file_headers.push(raw_line.to_owned());
            }
            continue;
        }
        if raw_line.starts_with("@@ ") {
            flush_hunk(
                &mut hunks,
                &file_headers,
                &mut cur_header,
                cur_meta,
                &mut cur_lines,
                &mut cur_raw,
            );
            cur_meta = parse_hunk_header(raw_line).unwrap_or((1, 0, 1, 0));
            old_ln = cur_meta.0;
            new_ln = cur_meta.2;
            cur_header = Some(raw_line.to_owned());
            continue;
        }
        if cur_header.is_none() {
            continue;
        }
        cur_raw.push(raw_line.to_owned());
        let mut st = CodeState::default();
        if let Some(body) = raw_line.strip_prefix('+') {
            added_lines += 1;
            let tokens = highlight_single_line(&language, body, &mut st);
            cur_lines.push(DiffHunkLineDto {
                kind: "add".to_owned(),
                old_line: None,
                new_line: Some(new_ln),
                text: body.to_owned(),
                tokens,
            });
            new_ln += 1;
        } else if let Some(body) = raw_line.strip_prefix('-') {
            removed_lines += 1;
            let tokens = highlight_single_line(&language, body, &mut st);
            cur_lines.push(DiffHunkLineDto {
                kind: "del".to_owned(),
                old_line: Some(old_ln),
                new_line: None,
                text: body.to_owned(),
                tokens,
            });
            old_ln += 1;
        } else if let Some(body) = raw_line.strip_prefix(' ') {
            let tokens = highlight_single_line(&language, body, &mut st);
            cur_lines.push(DiffHunkLineDto {
                kind: "context".to_owned(),
                old_line: Some(old_ln),
                new_line: Some(new_ln),
                text: body.to_owned(),
                tokens,
            });
            old_ln += 1;
            new_ln += 1;
        } else {
            cur_lines.push(DiffHunkLineDto {
                kind: "meta".to_owned(),
                old_line: None,
                new_line: None,
                text: raw_line.to_owned(),
                tokens: Vec::new(),
            });
        }
    }
    flush_hunk(
        &mut hunks,
        &file_headers,
        &mut cur_header,
        cur_meta,
        &mut cur_lines,
        &mut cur_raw,
    );

    Ok(GitDiffBaseDto {
        file_path: rel,
        base_ref: base_clean.unwrap_or_else(|| "HEAD".to_owned()),
        staged,
        language,
        diff_text,
        added_lines,
        removed_lines,
        hunks,
        branches,
    })
}

pub fn git_stage_hunk_blocking(
    canonical_root: &Path,
    patch: &str,
    reverse: bool,
    cached: bool,
) -> Result<GitStatusDto, String> {
    if patch.trim().is_empty() {
        return Err("EINVAL: hunk patch must not be empty".to_owned());
    }
    let mut normalized = patch.to_owned();
    if !normalized.ends_with('\n') {
        normalized.push('\n');
    }
    let mut args = vec!["apply", "--unidiff-zero", "--recount"];
    if cached {
        args.push("--cached");
    }
    if reverse {
        args.push("--reverse");
    }
    args.push("-");

    let out = run_cmd(
        "git",
        Some(canonical_root),
        &args,
        Some(normalized.as_bytes()),
        MAX_GIT_TIMEOUT,
    )?;
    if out.exit_code != 0 {
        return Err(format!(
            "git apply hunk failed: {}",
            out.stderr.trim().if_empty(&out.stdout)
        ));
    }
    compute_git_status(canonical_root)
}

pub fn git_worktrees_blocking(
    canonical_root: &Path,
    action: &str,
    worktree_path: Option<&str>,
    branch: Option<&str>,
    create_branch: bool,
    force: bool,
) -> Result<GitWorktreesResultDto, String> {
    let act = action.trim().to_ascii_lowercase();
    let mut message = String::new();
    match act.as_str() {
        "list" => {}
        "add" => {
            let target = worktree_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "EINVAL: worktree destination path is required".to_owned())?;
            if target.contains('\0') {
                return Err("EINVAL: invalid worktree path".to_owned());
            }
            let br = branch
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(validate_git_ref)
                .transpose()?;
            let mut args: Vec<&str> = vec!["worktree", "add"];
            if create_branch {
                let b = br.as_deref().ok_or_else(|| {
                    "EINVAL: branch name required when creating a new worktree branch".to_owned()
                })?;
                args.push("-b");
                args.push(b);
                args.push(target);
            } else {
                args.push(target);
                if let Some(ref b) = br {
                    args.push(b.as_str());
                }
            }
            let out = run_cmd("git", Some(canonical_root), &args, None, MAX_GIT_TIMEOUT)?;
            if out.exit_code != 0 {
                return Err(format!(
                    "git worktree add failed: {}",
                    out.stderr.trim().if_empty(&out.stdout)
                ));
            }
            message = format!("Created worktree at {target}");
        }
        "remove" => {
            let target = worktree_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "EINVAL: worktree path is required to remove".to_owned())?;
            let mut args = vec!["worktree", "remove"];
            if force {
                args.push("--force");
            }
            args.push(target);
            let out = run_cmd("git", Some(canonical_root), &args, None, MAX_GIT_TIMEOUT)?;
            if out.exit_code != 0 {
                return Err(format!(
                    "git worktree remove failed: {}",
                    out.stderr.trim().if_empty(&out.stdout)
                ));
            }
            message = format!("Removed worktree {target}");
        }
        _ => {
            return Err(format!(
                "EINVAL: unknown worktree action '{action}' (expected list, add, or remove)"
            ));
        }
    }

    let list_out = run_cmd(
        "git",
        Some(canonical_root),
        &["worktree", "list", "--porcelain"],
        None,
        MAX_GIT_TIMEOUT,
    )?;
    let mut worktrees = Vec::new();
    let mut cur_path = String::new();
    let mut cur_head = String::new();
    let mut cur_branch = String::new();
    let mut cur_bare = false;
    let mut cur_detached = false;
    let push_cur = |worktrees: &mut Vec<GitWorktreeEntryDto>,
                    cur_path: &mut String,
                    cur_head: &mut String,
                    cur_branch: &mut String,
                    cur_bare: &mut bool,
                    cur_detached: &mut bool| {
        if !cur_path.is_empty() {
            let is_main = worktrees.is_empty();
            worktrees.push(GitWorktreeEntryDto {
                path: std::mem::take(cur_path),
                head: std::mem::take(cur_head),
                branch: std::mem::take(cur_branch),
                is_main,
                bare: *cur_bare,
                detached: *cur_detached,
            });
            *cur_bare = false;
            *cur_detached = false;
        }
    };

    for line in list_out.stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            push_cur(
                &mut worktrees,
                &mut cur_path,
                &mut cur_head,
                &mut cur_branch,
                &mut cur_bare,
                &mut cur_detached,
            );
            continue;
        }
        if let Some(p) = trimmed.strip_prefix("worktree ") {
            cur_path = p.to_owned();
        } else if let Some(h) = trimmed.strip_prefix("HEAD ") {
            cur_head = h.chars().take(12).collect();
        } else if let Some(b) = trimmed.strip_prefix("branch ") {
            cur_branch = b.strip_prefix("refs/heads/").unwrap_or(b).to_owned();
        } else if trimmed == "bare" {
            cur_bare = true;
        } else if trimmed == "detached" {
            cur_detached = true;
        }
    }
    push_cur(
        &mut worktrees,
        &mut cur_path,
        &mut cur_head,
        &mut cur_branch,
        &mut cur_bare,
        &mut cur_detached,
    );

    Ok(GitWorktreesResultDto {
        ok: true,
        message,
        worktrees,
    })
}

pub fn git_clone_blocking(url: &str, destination_dir: &str) -> Result<PathBuf, String> {
    let safe_url = validate_clone_url(url)?;
    let dest = destination_dir.trim();
    if dest.is_empty() || dest.contains('\0') {
        return Err("EINVAL: destination directory is required".to_owned());
    }
    let dest_path = PathBuf::from(dest);
    if dest_path
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("EINVAL: destination directory must not contain '..'".to_owned());
    }
    if dest_path.exists() {
        return Err(format!("Destination already exists: {dest}"));
    }
    if let Some(parent) = dest_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create parent directory: {e}"))?;
    }
    let dest_str = dest_path.to_string_lossy().to_string();
    let out = run_cmd(
        "git",
        None,
        &["clone", "--", &safe_url, &dest_str],
        None,
        MAX_CLONE_TIMEOUT,
    )?;
    if out.exit_code != 0 {
        return Err(format!(
            "git clone failed: {}",
            out.stderr.trim().if_empty(&out.stdout)
        ));
    }
    fs::canonicalize(&dest_path).map_err(|e| format!("Cloned directory cannot be resolved: {e}"))
}

fn gh_is_available() -> bool {
    Command::new("gh")
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[allow(clippy::too_many_arguments)]
pub fn git_pr_blocking(
    canonical_root: &Path,
    action: &str,
    title: Option<&str>,
    body: Option<&str>,
    base_branch: Option<&str>,
    head_branch: Option<&str>,
    draft: bool,
    visibility: Option<&str>,
) -> Result<GitPrResultDto, String> {
    let act = action.trim().to_ascii_lowercase();
    let gh_available = gh_is_available();

    match act.as_str() {
        "draft_ai" => {
            let status = compute_git_status(canonical_root)?;
            let head = head_branch
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| status.branch.clone());
            let base = base_branch
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("main")
                .to_owned();

            let staged_diff = run_cmd(
                "git",
                Some(canonical_root),
                &["diff", "--cached", "--no-color"],
                None,
                Duration::from_secs(15),
            )
            .map(|o| o.stdout)
            .unwrap_or_default();
            let working_diff = if staged_diff.trim().is_empty() {
                run_cmd(
                    "git",
                    Some(canonical_root),
                    &["diff", "--no-color"],
                    None,
                    Duration::from_secs(15),
                )
                .map(|o| o.stdout)
                .unwrap_or_default()
            } else {
                staged_diff
            };

            // Build structured AI prompts through `brulion-codeai` so the prompt contract stays
            // identical to pre-Rust Brulion, plus synthesize a deterministic local summary ready
            // to edit immediately even offline.
            let _commit_req = build_commit_request(&head, &working_diff);
            let range_spec = format!("{base}..HEAD");
            let commits_log = run_cmd(
                "git",
                Some(canonical_root),
                &["log", "--oneline", &range_spec],
                None,
                Duration::from_secs(10),
            )
            .map(|o| o.stdout)
            .unwrap_or_default();
            let stat_out = run_cmd(
                "git",
                Some(canonical_root),
                &["diff", "--stat", &range_spec],
                None,
                Duration::from_secs(10),
            )
            .map(|o| o.stdout)
            .unwrap_or_default();
            let template = pull_request_template_in(&canonical_root.to_string_lossy());
            let range = BranchRange {
                base: base.clone(),
                head: head.clone(),
                commits: commits_log.clone(),
                stat: stat_out.clone(),
                patch: working_diff.clone(),
                pull_request_template: template,
                conversation: String::new(),
            };
            let _pr_req = build_pr_request(&range);

            let first_commit_title = commits_log
                .lines()
                .next()
                .and_then(|l| l.split_once(' '))
                .map(|(_, msg)| msg.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    let clean_branch = head.replace(['/', '-', '_'], " ");
                    if clean_branch.trim().is_empty() {
                        "Update repository changes".to_owned()
                    } else {
                        format!("Update {clean_branch}")
                    }
                });

            let changed_count =
                status.staged.len() + status.unstaged.len() + status.untracked.len();
            let first_path = status
                .staged
                .first()
                .or_else(|| status.unstaged.first())
                .or_else(|| status.untracked.first())
                .map(|f| f.path.as_str());
            let commit_summary = if changed_count == 1
                && let Some(p) = first_path
            {
                format!("Update {p}")
            } else if changed_count > 1 {
                format!("Update {changed_count} files on {head}")
            } else {
                first_commit_title.clone()
            };

            let synthesized = format!(
                "{first_commit_title}\n\n## Summary\n{}\n\n## Changes\n{}",
                if commits_log.trim().is_empty() {
                    format!("- Changes on `{head}` targeting `{base}`")
                } else {
                    commits_log
                        .lines()
                        .take(12)
                        .map(|l| format!("- {l}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                },
                if stat_out.trim().is_empty() {
                    "- Working tree changes".to_owned()
                } else {
                    format!("```text\n{}\n```", stat_out.trim())
                }
            );
            let parsed_pr = read_pull_request(&synthesized);
            Ok(GitPrResultDto {
                ok: true,
                action: act,
                message: "Drafted commit & PR text via brulion-codeai".to_owned(),
                url: None,
                drafted_title: Some(if parsed_pr.title.is_empty() {
                    first_commit_title
                } else {
                    parsed_pr.title
                }),
                drafted_body: Some(parsed_pr.body),
                drafted_commit: Some(commit_summary),
                pull_requests: Vec::new(),
                gh_available,
            })
        }
        "list" => {
            if !gh_available {
                return Ok(GitPrResultDto {
                    ok: true,
                    action: act,
                    message: "GitHub CLI (gh) is not installed on PATH".to_owned(),
                    url: None,
                    drafted_title: None,
                    drafted_body: None,
                    drafted_commit: None,
                    pull_requests: Vec::new(),
                    gh_available: false,
                });
            }
            let out = run_cmd(
                "gh",
                Some(canonical_root),
                &[
                    "pr",
                    "list",
                    "--limit",
                    "25",
                    "--json",
                    "number,title,state,url,headRefName,baseRefName,isDraft,author",
                ],
                None,
                MAX_GIT_TIMEOUT,
            )?;
            if out.exit_code != 0 {
                return Ok(GitPrResultDto {
                    ok: false,
                    action: act,
                    message: out.stderr.trim().if_empty(&out.stdout).to_owned(),
                    url: None,
                    drafted_title: None,
                    drafted_body: None,
                    drafted_commit: None,
                    pull_requests: Vec::new(),
                    gh_available: true,
                });
            }
            let raw: Vec<serde_json::Value> = serde_json::from_str(&out.stdout).unwrap_or_default();
            let prs = raw
                .into_iter()
                .map(|v| GitPrItemDto {
                    number: v.get("number").and_then(|x| x.as_u64()).unwrap_or(0),
                    title: v
                        .get("title")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    state: v
                        .get("state")
                        .and_then(|x| x.as_str())
                        .unwrap_or("OPEN")
                        .to_owned(),
                    url: v
                        .get("url")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    head_ref: v
                        .get("headRefName")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    base_ref: v
                        .get("baseRefName")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    is_draft: v.get("isDraft").and_then(|x| x.as_bool()).unwrap_or(false),
                    author: v
                        .get("author")
                        .and_then(|a| a.get("login"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_owned(),
                })
                .collect();
            Ok(GitPrResultDto {
                ok: true,
                action: act,
                message: String::new(),
                url: None,
                drafted_title: None,
                drafted_body: None,
                drafted_commit: None,
                pull_requests: prs,
                gh_available: true,
            })
        }
        "create" => {
            if !gh_available {
                return Err("GitHub CLI (gh) is not installed on PATH".to_owned());
            }
            let pr_title = title
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "EINVAL: pull request title is required".to_owned())?;
            let pr_body = body.unwrap_or("");
            let mut args = vec!["pr", "create", "--title", pr_title, "--body", pr_body];
            let base_ref = base_branch
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(validate_git_ref)
                .transpose()?;
            if let Some(ref b) = base_ref {
                args.push("--base");
                args.push(b.as_str());
            }
            if draft {
                args.push("--draft");
            }
            let out = run_cmd("gh", Some(canonical_root), &args, None, MAX_GIT_TIMEOUT)?;
            if out.exit_code != 0 {
                return Err(format!(
                    "gh pr create failed: {}",
                    out.stderr.trim().if_empty(&out.stdout)
                ));
            }
            let url = out
                .stdout
                .lines()
                .find(|l| l.trim().starts_with("http"))
                .map(|l| l.trim().to_owned());
            Ok(GitPrResultDto {
                ok: true,
                action: act,
                message: "Pull request created".to_owned(),
                url,
                drafted_title: None,
                drafted_body: None,
                drafted_commit: None,
                pull_requests: Vec::new(),
                gh_available: true,
            })
        }
        "publish" => {
            if !gh_available {
                return Err("GitHub CLI (gh) is not installed on PATH".to_owned());
            }
            let vis_flag = match visibility.map(str::trim).unwrap_or("private") {
                "public" => "--public",
                _ => "--private",
            };
            let mut args = vec!["repo", "create", "--source=.", "--push", vis_flag];
            let repo_name = title.map(str::trim).filter(|s| !s.is_empty());
            if let Some(name) = repo_name {
                args.insert(2, name);
            }
            let out = run_cmd("gh", Some(canonical_root), &args, None, MAX_GIT_TIMEOUT)?;
            if out.exit_code != 0 {
                return Err(format!(
                    "gh repo create failed: {}",
                    out.stderr.trim().if_empty(&out.stdout)
                ));
            }
            let url = out
                .stdout
                .lines()
                .chain(out.stderr.lines())
                .find(|l| l.contains("https://"))
                .map(|l| l.trim().to_owned());
            Ok(GitPrResultDto {
                ok: true,
                action: act,
                message: "Repository published".to_owned(),
                url,
                drafted_title: None,
                drafted_body: None,
                drafted_commit: None,
                pull_requests: Vec::new(),
                gh_available: true,
            })
        }
        _ => Err(format!(
            "EINVAL: unknown PR action '{action}' (expected list, create, publish, or draft_ai)"
        )),
    }
}

pub fn repo_search_blocking(
    canonical_root: &Path,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
    max_results: usize,
) -> Result<CodeSearchResultDto, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(CodeSearchResultDto {
            query: String::new(),
            total_matches: 0,
            files_scanned: 0,
            truncated: false,
            matches: Vec::new(),
        });
    }
    let cap = max_results.clamp(1, 500);
    let needle_lower = trimmed.to_lowercase();

    let mut matches = Vec::new();
    let mut files_scanned = 0usize;
    let mut truncated = false;

    for entry in WalkDir::new(canonical_root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !(e.file_type().is_dir()
                && matches!(
                    name.as_ref(),
                    ".git" | "node_modules" | "target" | "dist" | "build" | ".next" | "__pycache__"
                ))
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        if files_scanned >= MAX_SEARCH_FILES_SCANNED {
            truncated = true;
            break;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > MAX_SEARCH_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(entry.path()) else {
            continue;
        };
        if bytes.iter().take(1024).any(|&b| b == 0) {
            continue; // skip binary files
        }
        let Ok(content) = String::from_utf8(bytes) else {
            continue;
        };
        files_scanned += 1;

        let rel = entry
            .path()
            .strip_prefix(canonical_root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();

        for (idx, line) in content.lines().enumerate() {
            let found = if use_regex {
                // Lightweight glob/alternation fallback without requiring regex in release deps:
                // supports `|` alternation and `^` / `$` anchors cleanly.
                find_simple_pattern(line, trimmed, case_sensitive)
            } else if case_sensitive {
                line.find(trimmed).map(|pos| (pos, trimmed.len()))
            } else {
                line.to_lowercase()
                    .find(&needle_lower)
                    .map(|pos| (pos, trimmed.len()))
            };

            if let Some((byte_col, byte_len)) = found {
                let col_chars = line[..byte_col.min(line.len())].chars().count();
                let len_chars = trimmed.chars().count().max(byte_len.min(64));
                matches.push(CodeSearchMatchDto {
                    path: rel.clone(),
                    line: idx + 1,
                    column: col_chars + 1,
                    length: len_chars,
                    text: line.chars().take(240).collect(),
                });
                if matches.len() >= cap {
                    truncated = true;
                    break;
                }
            }
        }
        if matches.len() >= cap {
            break;
        }
    }

    Ok(CodeSearchResultDto {
        query: trimmed.to_owned(),
        total_matches: matches.len(),
        files_scanned,
        truncated,
        matches,
    })
}

fn find_simple_pattern(line: &str, pattern: &str, case_sensitive: bool) -> Option<(usize, usize)> {
    let hay = if case_sensitive {
        line.to_owned()
    } else {
        line.to_lowercase()
    };
    for alt in pattern.split('|') {
        let mut part = if case_sensitive {
            alt.to_owned()
        } else {
            alt.to_lowercase()
        };
        let anchored_start = part.starts_with('^');
        if anchored_start {
            part.remove(0);
        }
        let anchored_end = part.ends_with('$');
        if anchored_end {
            part.pop();
        }
        if part.is_empty() {
            continue;
        }
        if anchored_start && anchored_end {
            if hay == part {
                return Some((0, part.len()));
            }
        } else if anchored_start {
            if hay.starts_with(&part) {
                return Some((0, part.len()));
            }
        } else if anchored_end {
            if hay.ends_with(&part) {
                return Some((hay.len().saturating_sub(part.len()), part.len()));
            }
        } else if let Some(pos) = hay.find(&part) {
            return Some((pos, part.len()));
        }
    }
    None
}

pub fn file_highlight_blocking(
    canonical_root: &Path,
    relative_path: &str,
) -> Result<CodeHighlightedFileDto, String> {
    let rel = validate_repo_relative_path(relative_path)?;
    let full = canonical_root.join(&rel);
    let canonical = fs::canonicalize(&full).map_err(|e| format!("Cannot read '{rel}': {e}"))?;
    if !canonical.starts_with(canonical_root) {
        return Err(format!("EACCES: path escapes project root: {rel}"));
    }
    let meta = fs::metadata(&canonical).map_err(|e| format!("Cannot stat '{rel}': {e}"))?;
    let truncated = meta.len() > MAX_HIGHLIGHT_BYTES;
    let raw = fs::read(&canonical).map_err(|e| format!("Cannot read '{rel}': {e}"))?;
    let slice = if raw.len() > MAX_HIGHLIGHT_BYTES as usize {
        &raw[..MAX_HIGHLIGHT_BYTES as usize]
    } else {
        &raw[..]
    };
    let text = String::from_utf8_lossy(slice);
    let language = language_of(&rel);
    let mut state = CodeState::default();
    let mut lines = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let tokens = highlight_single_line(&language, line, &mut state);
        lines.push(HighlightedLineDto {
            line_number: idx + 1,
            text: line.to_owned(),
            tokens,
        });
    }
    let total_lines = lines.len();
    Ok(CodeHighlightedFileDto {
        path: rel,
        language,
        total_lines,
        truncated,
        lines,
    })
}

fn current_dates_now() -> DatesNow {
    let tz = TimeZone::system();
    let now_dt = tz.to_datetime(Timestamp::now());
    DatesNow::new(now_dt, tz)
}

fn extract_frontmatter_str(content: &str, key: &str) -> String {
    let mut lines = content.lines();
    if lines.next().map(str::trim) != Some("---") {
        return String::new();
    }
    let prefix = format!("{}:", key.to_ascii_lowercase());
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && format!("{}:", k.trim().to_ascii_lowercase()) == prefix
        {
            return v.trim().trim_matches('"').trim_matches('\'').to_owned();
        }
    }
    String::new()
}

pub fn code_threads_list_blocking(
    vault_root: &Path,
    project_filter: Option<&str>,
) -> Result<CodeThreadsListDto, String> {
    let now = current_dates_now();
    let filter_lower = project_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let mut threads = Vec::new();
    let candidate_dirs = [
        vault_root.join(".brulion").join("chats"),
        vault_root.join("chats"),
    ];
    for dir in candidate_dirs {
        if !dir.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&dir).max_depth(2).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            if entry.path().extension().and_then(|s| s.to_str()) != Some("md") {
                continue;
            }
            let Ok(content) = fs::read_to_string(entry.path()) else {
                continue;
            };
            let rel = entry
                .path()
                .strip_prefix(vault_root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            let project = extract_frontmatter_str(&content, "project");
            if let Some(ref flt) = filter_lower
                && !project.is_empty()
                && !project.to_lowercase().contains(flt)
            {
                continue;
            }
            let title = {
                let fm_title = extract_frontmatter_str(&content, "title");
                if !fm_title.is_empty() {
                    fm_title
                } else {
                    entry
                        .path()
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Thread")
                        .to_owned()
                }
            };
            let pinned = extract_frontmatter_str(&content, "pinned").eq_ignore_ascii_case("true");
            let archived =
                extract_frontmatter_str(&content, "archived").eq_ignore_ascii_case("true");
            let state = read_thread_state(&content);
            let sec = section_of(
                &state,
                &ThreadFacts {
                    pinned,
                    archived,
                    needs_user: false,
                },
                now.datetime,
            );
            let updated_at_ms = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);

            threads.push(CodeThreadItemDto {
                path: rel,
                title,
                project,
                section: section_name(sec).to_owned(),
                settled_at: state.settled.map(format_thread_time),
                snoozed_until: state.snoozed_until.map(format_thread_time),
                never_auto_settle: state.never_auto_settle,
                updated_at_ms,
            });
        }
    }

    threads.sort_by_key(|a| std::cmp::Reverse(a.updated_at_ms));
    Ok(CodeThreadsListDto { threads })
}

pub fn code_threads_action_blocking(
    vault_root: &Path,
    thread_rel_path: &str,
    action: &str,
    preset: Option<&str>,
    custom_until: Option<&str>,
    never: Option<bool>,
) -> Result<CodeThreadItemDto, String> {
    let rel = validate_repo_relative_path(thread_rel_path)?;
    let full = vault_root.join(&rel);
    let canonical =
        fs::canonicalize(&full).map_err(|e| format!("Thread file not found '{rel}': {e}"))?;
    let canon_vault =
        fs::canonicalize(vault_root).map_err(|e| format!("Vault root invalid: {e}"))?;
    if !canonical.starts_with(&canon_vault) {
        return Err(format!("EACCES: thread path escapes vault root: {rel}"));
    }

    let content =
        fs::read_to_string(&canonical).map_err(|e| format!("Cannot read thread '{rel}': {e}"))?;
    let now = current_dates_now();

    let updated = match action.trim().to_ascii_lowercase().as_str() {
        "settle" => settle(&content, now.datetime),
        "unsettle" => unsettle(&content),
        "snooze" => {
            let until = if let Some(raw) = custom_until.map(str::trim).filter(|s| !s.is_empty()) {
                parse_thread_time(raw)
            } else {
                let p = preset
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("1h");
                snooze_end(p, &now)
            };
            snooze(&content, until)
        }
        "wake" => wake(&content),
        "never_auto_settle" => set_never_auto_settle(&content, never.unwrap_or(true)),
        other => {
            return Err(format!(
                "EINVAL: unknown thread action '{other}' (expected settle, unsettle, snooze, wake, never_auto_settle)"
            ));
        }
    };

    fs::write(&canonical, &updated)
        .map_err(|e| format!("Cannot write updated thread '{rel}': {e}"))?;

    let state = read_thread_state(&updated);
    let pinned = extract_frontmatter_str(&updated, "pinned").eq_ignore_ascii_case("true");
    let archived = extract_frontmatter_str(&updated, "archived").eq_ignore_ascii_case("true");
    let sec = section_of(
        &state,
        &ThreadFacts {
            pinned,
            archived,
            needs_user: false,
        },
        now.datetime,
    );
    let title = {
        let t = extract_frontmatter_str(&updated, "title");
        if !t.is_empty() {
            t
        } else {
            canonical
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Thread")
                .to_owned()
        }
    };

    Ok(CodeThreadItemDto {
        path: rel,
        title,
        project: extract_frontmatter_str(&updated, "project"),
        section: section_name(sec).to_owned(),
        settled_at: state.settled.map(format_thread_time),
        snoozed_until: state.snoozed_until.map(format_thread_time),
        never_auto_settle: state.never_auto_settle,
        updated_at_ms: Timestamp::now().as_millisecond(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PersistedScriptsFile {
    #[serde(default)]
    scripts: Vec<CodeScriptEntryDto>,
}

pub fn code_scripts_load_blocking(canonical_root: &Path) -> Result<CodeScriptsResultDto, String> {
    let mut scripts: Vec<CodeScriptEntryDto> = Vec::new();
    let custom_path = canonical_root.join(".brulion").join("scripts.json");
    if let Ok(raw) = fs::read_to_string(&custom_path)
        && let Ok(parsed) = serde_json::from_str::<PersistedScriptsFile>(&raw)
    {
        for mut s in parsed.scripts {
            s.source = "project".to_owned();
            scripts.push(s);
        }
    }

    // Discover `package.json` scripts
    let pkg_path = canonical_root.join("package.json");
    if let Ok(raw) = fs::read_to_string(&pkg_path)
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        && let Some(obj) = val.get("scripts").and_then(|s| s.as_object())
    {
        let ordered: BTreeMap<_, _> = obj.iter().collect();
        for (name, cmd) in ordered {
            if let Some(cmd_str) = cmd.as_str() {
                scripts.push(CodeScriptEntryDto {
                    id: format!("pkg-{name}"),
                    name: format!("npm run {name}"),
                    command: format!("npm run {name}"),
                    source: format!("package.json ({cmd_str})"),
                });
            }
        }
    }

    // Discover Cargo workspace if Cargo.toml exists
    if canonical_root.join("Cargo.toml").is_file() {
        scripts.push(CodeScriptEntryDto {
            id: "cargo-test".to_owned(),
            name: "cargo test".to_owned(),
            command: "cargo test".to_owned(),
            source: "Cargo.toml".to_owned(),
        });
    }

    Ok(CodeScriptsResultDto { scripts })
}

pub fn code_scripts_save_blocking(
    canonical_root: &Path,
    scripts: Vec<CodeScriptEntryDto>,
) -> Result<CodeScriptsResultDto, String> {
    let dir = canonical_root.join(".brulion");
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create .brulion folder: {e}"))?;
    let custom_only: Vec<CodeScriptEntryDto> = scripts
        .into_iter()
        .filter(|s| {
            s.source == "project" && !s.name.trim().is_empty() && !s.command.trim().is_empty()
        })
        .map(|mut s| {
            s.source = "project".to_owned();
            s
        })
        .collect();
    let payload = PersistedScriptsFile {
        scripts: custom_only,
    };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed serializing scripts.json: {e}"))?;
    fs::write(dir.join("scripts.json"), json)
        .map_err(|e| format!("Cannot save .brulion/scripts.json: {e}"))?;
    code_scripts_load_blocking(canonical_root)
}

fn program_on_path(bin: &str) -> bool {
    let checker = if cfg!(windows) { "where" } else { "which" };
    Command::new(checker)
        .arg(bin)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn detect_available_ides() -> Vec<CodeIdeOptionDto> {
    vec![
        CodeIdeOptionDto {
            id: "vscode".to_owned(),
            label: "VS Code".to_owned(),
            available: program_on_path("code"),
        },
        CodeIdeOptionDto {
            id: "cursor".to_owned(),
            label: "Cursor".to_owned(),
            available: program_on_path("cursor"),
        },
        CodeIdeOptionDto {
            id: "zed".to_owned(),
            label: "Zed".to_owned(),
            available: program_on_path("zed"),
        },
        CodeIdeOptionDto {
            id: "idea".to_owned(),
            label: "IntelliJ IDEA".to_owned(),
            available: program_on_path("idea"),
        },
        CodeIdeOptionDto {
            id: "system".to_owned(),
            label: "System default".to_owned(),
            available: true,
        },
    ]
}

pub fn open_in_ide_blocking(
    canonical_root: &Path,
    ide: Option<&str>,
    relative_path: Option<&str>,
    line: Option<u32>,
) -> Result<CodeOpenIdeResultDto, String> {
    let available_ides = detect_available_ides();
    let chosen = ide
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| {
            available_ides
                .iter()
                .find(|i| i.available)
                .map(|i| i.id.clone())
                .unwrap_or_else(|| "system".to_owned())
        });

    let target_path = if let Some(rel) = relative_path.map(str::trim).filter(|s| !s.is_empty()) {
        let safe = validate_repo_relative_path(rel)?;
        canonical_root.join(safe)
    } else {
        canonical_root.to_path_buf()
    };
    let target_str = target_path.to_string_lossy().to_string();

    if chosen == "probe" {
        return Ok(CodeOpenIdeResultDto {
            ok: true,
            ide: "probe".to_owned(),
            message: String::new(),
            available_ides,
        });
    }

    let mut cmd = match chosen.as_str() {
        "vscode" | "code" => {
            let mut c = Command::new("code");
            if let Some(ln) = line {
                c.arg("--goto").arg(format!("{target_str}:{ln}"));
            } else {
                c.arg(&target_str);
            }
            c
        }
        "cursor" => {
            let mut c = Command::new("cursor");
            if let Some(ln) = line {
                c.arg("--goto").arg(format!("{target_str}:{ln}"));
            } else {
                c.arg(&target_str);
            }
            c
        }
        "zed" => {
            let mut c = Command::new("zed");
            if let Some(ln) = line {
                c.arg(format!("{target_str}:{ln}"));
            } else {
                c.arg(&target_str);
            }
            c
        }
        "idea" => {
            let mut c = Command::new("idea");
            if let Some(ln) = line {
                c.arg("--line").arg(ln.to_string()).arg(&target_str);
            } else {
                c.arg(&target_str);
            }
            c
        }
        _ => {
            #[cfg(target_os = "macos")]
            let mut c = Command::new("open");
            #[cfg(target_os = "windows")]
            let mut c = {
                let mut x = Command::new("cmd");
                x.args(["/C", "start", ""]);
                x
            };
            #[cfg(all(unix, not(target_os = "macos")))]
            let mut c = Command::new("xdg-open");
            c.arg(&target_str);
            c
        }
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed opening '{chosen}': {e}"))?;

    Ok(CodeOpenIdeResultDto {
        ok: true,
        ide: chosen.clone(),
        message: format!("Opened in {chosen}"),
        available_ides,
    })
}

trait StrExt {
    fn if_empty<'a>(&'a self, fallback: &'a str) -> &'a str;
}

impl StrExt for str {
    fn if_empty<'a>(&'a self, fallback: &'a str) -> &'a str {
        if self.trim().is_empty() {
            fallback.trim()
        } else {
            self
        }
    }
}

// ---------------------------------------------------------------------------
// Tauri IPC Commands (13 commands)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn code_git_remote_op<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    op: String,
    remote: Option<String>,
    branch: Option<String>,
    set_upstream: Option<bool>,
) -> Result<GitRemoteOpResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_remote_op_blocking(
            &root,
            &op,
            remote.as_deref(),
            branch.as_deref(),
            set_upstream.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("Git remote op task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_stash<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    action: String,
    message: Option<String>,
    stash_ref: Option<String>,
    include_untracked: Option<bool>,
) -> Result<GitStashResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_stash_blocking(
            &root,
            &action,
            message.as_deref(),
            stash_ref.as_deref(),
            include_untracked.unwrap_or(true),
        )
    })
    .await
    .map_err(|e| format!("Git stash task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_diff_base<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    file_path: String,
    base_ref: Option<String>,
    staged: Option<bool>,
) -> Result<GitDiffBaseDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_diff_base_blocking(
            &root,
            &file_path,
            base_ref.as_deref(),
            staged.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("Git diff base task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_stage_hunk<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    patch: String,
    reverse: Option<bool>,
    cached: Option<bool>,
) -> Result<GitStatusDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_stage_hunk_blocking(
            &root,
            &patch,
            reverse.unwrap_or(false),
            cached.unwrap_or(true),
        )
    })
    .await
    .map_err(|e| format!("Git stage hunk task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_worktrees<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    action: String,
    path: Option<String>,
    branch: Option<String>,
    create_branch: Option<bool>,
    force: Option<bool>,
) -> Result<GitWorktreesResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_worktrees_blocking(
            &root,
            &action,
            path.as_deref(),
            branch.as_deref(),
            create_branch.unwrap_or(false),
            force.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("Git worktrees task failed: {e}"))?
}

#[tauri::command]
pub async fn code_git_clone<R: Runtime>(
    app: AppHandle<R>,
    url: String,
    destination_dir: String,
    name: Option<String>,
) -> Result<CodeProjectDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let cloned_root = git_clone_blocking(&url, &destination_dir)?;
        let root_str = cloned_root.to_string_lossy().to_string();
        let record = {
            let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.add_project(&root_str, name.as_deref())?
        };
        let status = compute_git_status(&cloned_root).ok();
        let dirty_count = status
            .as_ref()
            .map(|s| s.staged.len() + s.unstaged.len() + s.untracked.len())
            .unwrap_or(0);
        Ok::<_, String>(CodeProjectDto {
            id: record.id,
            name: record.name,
            root_path: record.root_path,
            added_at: record.added_at,
            is_git_repo: status.as_ref().is_some_and(|s| s.is_git_repo),
            current_branch: status
                .as_ref()
                .map(|s| s.branch.clone())
                .unwrap_or_default(),
            dirty_count,
        })
    })
    .await
    .map_err(|e| format!("Git clone task failed: {e}"))?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn code_git_pr<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    action: String,
    title: Option<String>,
    body: Option<String>,
    base_branch: Option<String>,
    head_branch: Option<String>,
    draft: Option<bool>,
    visibility: Option<String>,
) -> Result<GitPrResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        git_pr_blocking(
            &root,
            &action,
            title.as_deref(),
            body.as_deref(),
            base_branch.as_deref(),
            head_branch.as_deref(),
            draft.unwrap_or(false),
            visibility.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Git PR task failed: {e}"))?
}

#[tauri::command]
pub async fn code_repo_search<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    query: String,
    case_sensitive: Option<bool>,
    use_regex: Option<bool>,
    max_results: Option<usize>,
) -> Result<CodeSearchResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        repo_search_blocking(
            &root,
            &query,
            case_sensitive.unwrap_or(false),
            use_regex.unwrap_or(false),
            max_results.unwrap_or(200),
        )
    })
    .await
    .map_err(|e| format!("Code repo search task failed: {e}"))?
}

#[tauri::command]
pub async fn code_file_highlight<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    relative_path: String,
) -> Result<CodeHighlightedFileDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        file_highlight_blocking(&root, &relative_path)
    })
    .await
    .map_err(|e| format!("Code file highlight task failed: {e}"))?
}

#[tauri::command]
pub async fn code_threads_list<R: Runtime>(
    app: AppHandle<R>,
    project_filter: Option<String>,
) -> Result<CodeThreadsListDto, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let guard = state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No active vault is open".to_owned())?
    };
    tauri::async_runtime::spawn_blocking(move || {
        code_threads_list_blocking(Path::new(&vault_root), project_filter.as_deref())
    })
    .await
    .map_err(|e| format!("Code threads list task failed: {e}"))?
}

#[tauri::command]
pub async fn code_threads_action<R: Runtime>(
    app: AppHandle<R>,
    thread_path: String,
    action: String,
    preset: Option<String>,
    custom_until: Option<String>,
    never: Option<bool>,
) -> Result<CodeThreadItemDto, String> {
    let vault_root = {
        let state = app.state::<Mutex<AppBackend>>();
        let guard = state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .active_vault_path()
            .map(str::to_owned)
            .ok_or_else(|| "No active vault is open".to_owned())?
    };
    tauri::async_runtime::spawn_blocking(move || {
        code_threads_action_blocking(
            Path::new(&vault_root),
            &thread_path,
            &action,
            preset.as_deref(),
            custom_until.as_deref(),
            never,
        )
    })
    .await
    .map_err(|e| format!("Code thread action task failed: {e}"))?
}

#[tauri::command]
pub async fn code_scripts_load<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
) -> Result<CodeScriptsResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        code_scripts_load_blocking(&root)
    })
    .await
    .map_err(|e| format!("Code scripts load task failed: {e}"))?
}

#[tauri::command]
pub async fn code_scripts_save<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    scripts: Vec<CodeScriptEntryDto>,
) -> Result<CodeScriptsResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        code_scripts_save_blocking(&root, scripts)
    })
    .await
    .map_err(|e| format!("Code scripts save task failed: {e}"))?
}

#[tauri::command]
pub async fn code_open_in_ide<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    ide: Option<String>,
    relative_path: Option<String>,
    line: Option<u32>,
) -> Result<CodeOpenIdeResultDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let root = {
            let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            guard.resolve_project_root(&project_id)?
        };
        open_in_ide_blocking(&root, ide.as_deref(), relative_path.as_deref(), line)
    })
    .await
    .map_err(|e| format!("Open in IDE task failed: {e}"))?
}

/// Keep unused CodeOkDto import warning-free if referenced by callers.
#[allow(dead_code)]
fn _unused_ok() -> CodeOkDto {
    CodeOkDto { ok: true }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_search_and_syntax_highlighting_work_on_temp_project() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join("main.rs"),
            "fn greet(name: &str) -> String {\n    // hello comment\n    format!(\"Hi {name}\")\n}\n",
        )
        .expect("write rust file");

        let found = repo_search_blocking(dir.path(), "greet", false, false, 50).expect("search");
        assert_eq!(found.total_matches, 1);
        assert_eq!(found.matches[0].path, "main.rs");
        assert_eq!(found.matches[0].line, 1);

        let hi = file_highlight_blocking(dir.path(), "main.rs").expect("highlight");
        assert_eq!(hi.language, "rust");
        assert_eq!(hi.total_lines, 4);
        assert!(hi.lines[0].tokens.iter().any(|t| t.kind == "keyword"));
        assert!(hi.lines[1].tokens.iter().any(|t| t.kind == "comment"));
    }

    #[test]
    fn code_threads_settle_snooze_and_wake_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let chats = dir.path().join(".brulion").join("chats");
        fs::create_dir_all(&chats).expect("mkdir chats");
        fs::write(
            chats.join("t1.md"),
            "---\ntitle: Fix terminal\nproject: brulion\n---\n\nHello agent\n",
        )
        .expect("write thread");

        let list = code_threads_list_blocking(dir.path(), Some("brulion")).expect("list");
        assert_eq!(list.threads.len(), 1);
        assert_eq!(list.threads[0].section, "active");

        let settled = code_threads_action_blocking(
            dir.path(),
            ".brulion/chats/t1.md",
            "settle",
            None,
            None,
            None,
        )
        .expect("settle");
        assert_eq!(settled.section, "settled");
        assert!(settled.settled_at.is_some());

        let snoozed = code_threads_action_blocking(
            dir.path(),
            ".brulion/chats/t1.md",
            "snooze",
            Some("3h"),
            None,
            None,
        )
        .expect("snooze");
        assert_eq!(snoozed.section, "snoozed");
        assert!(snoozed.snoozed_until.is_some());

        let woken = code_threads_action_blocking(
            dir.path(),
            ".brulion/chats/t1.md",
            "wake",
            None,
            None,
            None,
        )
        .expect("wake");
        assert!(woken.snoozed_until.is_none());
    }

    #[test]
    fn scripts_load_and_save_merge_package_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join("package.json"),
            r#"{"scripts":{"dev":"vite","test":"vitest"}}"#,
        )
        .expect("write pkg");

        let saved = code_scripts_save_blocking(
            dir.path(),
            vec![CodeScriptEntryDto {
                id: "s1".to_owned(),
                name: "Check all".to_owned(),
                command: "npm test".to_owned(),
                source: "project".to_owned(),
            }],
        )
        .expect("save scripts");
        assert!(saved.scripts.iter().any(|s| s.name == "Check all"));
        assert!(saved.scripts.iter().any(|s| s.name == "npm run dev"));
    }

    #[test]
    fn git_stash_diff_hunk_and_ai_pr_draft_work_on_temp_repo() {
        if Command::new("git").arg("--version").status().is_err() {
            return;
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        let _ = run_cmd(
            "git",
            Some(root),
            &["init", "-b", "main"],
            None,
            MAX_GIT_TIMEOUT,
        );
        let _ = run_cmd(
            "git",
            Some(root),
            &["config", "user.name", "Test"],
            None,
            MAX_GIT_TIMEOUT,
        );
        let _ = run_cmd(
            "git",
            Some(root),
            &["config", "user.email", "t@example.com"],
            None,
            MAX_GIT_TIMEOUT,
        );
        fs::write(root.join("app.ts"), "const a = 1;\nconst b = 2;\n").expect("write");
        let _ = run_cmd("git", Some(root), &["add", "."], None, MAX_GIT_TIMEOUT);
        let _ = run_cmd(
            "git",
            Some(root),
            &["commit", "-m", "init"],
            None,
            MAX_GIT_TIMEOUT,
        );

        fs::write(root.join("app.ts"), "const a = 1;\nconst b = 42;\n").expect("edit");

        let diff = git_diff_base_blocking(root, "app.ts", Some("HEAD"), false).expect("diff base");
        assert_eq!(diff.language, "typescript");
        assert_eq!(diff.hunks.len(), 1);
        assert_eq!(diff.added_lines, 1);

        // Stage the single hunk via `git apply --cached`
        let st = git_stage_hunk_blocking(root, &diff.hunks[0].raw_patch, false, true)
            .expect("stage hunk");
        assert!(st.staged.iter().any(|f| f.path == "app.ts"));

        // Draft AI commit & PR text via brulion-codeai
        let pr = git_pr_blocking(
            root,
            "draft_ai",
            None,
            None,
            Some("main"),
            None,
            false,
            None,
        )
        .expect("draft ai");
        assert!(pr.ok);
        assert!(pr.drafted_commit.is_some());
        assert!(pr.drafted_title.is_some());

        // Stash push & pop
        let pushed =
            git_stash_blocking(root, "push", Some("wip test"), None, true).expect("stash push");
        assert_eq!(pushed.stashes.len(), 1);
        assert_eq!(pushed.stashes[0].message, "wip test");
        let popped =
            git_stash_blocking(root, "pop", None, Some("stash@{0}"), true).expect("stash pop");
        assert!(popped.stashes.is_empty());
    }
}
