//! Extended Code mode Git, Search, Syntax Highlighting, Worktrees/Clone, PR/AI drafting,
//! Code Threads (`brulion-codethreads`), Project Scripts, and IDE integration (Milestone 10A).
//!
//! Wires `brulion-app-code`, `brulion-codeai`, and `brulion-codethreads` into `src-tauri`
//! with `#![forbid(unsafe_code)]`.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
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
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};
use walkdir::WalkDir;

use crate::backend::AppBackend;
use crate::code_mode::{
    CodeModeRuntime, CodeOkDto, CodeProjectDto, GitStatusDto, compute_git_status,
    validate_repo_relative_path,
};
use crate::paths::{
    AiProviderKind, canonicalize_clean, normalize_root_str, strip_windows_verbatim_prefix,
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

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeScriptEntryDto {
    pub id: String,
    pub name: String,
    pub command: String,
    /// `"project"` (editable in `.brulion/scripts.json`) or `"t3.json"` / `".brulion/code.json"` /
    /// `"package.json (...)"` / `"Cargo.toml"` (discovered).
    pub source: String,
    #[serde(
        rename = "previewUrl",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub preview_url: Option<String>,
    #[serde(rename = "autoOpenPreview", default, skip_serializing_if = "is_false")]
    pub auto_open_preview: bool,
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

    // Drain stdout and stderr concurrently on dedicated reader threads BEFORE waiting on the
    // child so commands emitting >64 KiB of output (diffs, logs) never deadlock on full pipes.
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_thread = stdout_pipe.map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_thread = stderr_pipe.map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });

    if let Some(input) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(input);
        drop(stdin);
    }

    let start = Instant::now();
    let exit_code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(t) = stdout_thread {
                        let _ = t.join();
                    }
                    if let Some(t) = stderr_thread {
                        let _ = t.join();
                    }
                    return Err(format!(
                        "Command '{program}' timed out after {}s",
                        timeout.as_secs()
                    ));
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(t) = stdout_thread {
                    let _ = t.join();
                }
                if let Some(t) = stderr_thread {
                    let _ = t.join();
                }
                return Err(format!("Failed waiting for '{program}': {e}"));
            }
        }
    };

    let stdout_bytes = stdout_thread
        .and_then(|t| t.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_thread
        .and_then(|t| t.join().ok())
        .unwrap_or_default();
    Ok(CmdOutput {
        exit_code,
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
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

    let mut args: Vec<&str> = vec!["--literal-pathspecs", "diff", "--no-color", "-U3"];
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

    // Parse unified diff headers and hunks with syntax tokens.
    // Split strictly on `\n` (not `.lines()`) so `\r` bytes in CRLF files are preserved
    // byte-for-byte in `raw_patch` for `git apply`.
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
            let display_header = hdr.strip_suffix('\r').unwrap_or(&hdr).to_owned();
            hunks.push(DiffHunkDto {
                index: hunks.len(),
                header: display_header,
                old_start: cur_meta.0,
                old_count: cur_meta.1,
                new_start: cur_meta.2,
                new_count: cur_meta.3,
                raw_patch,
                lines: std::mem::take(cur_lines),
            });
        }
    };

    for raw_with_nl in diff_text.split_inclusive('\n') {
        let raw_line = raw_with_nl.strip_suffix('\n').unwrap_or(raw_with_nl);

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

        if raw_line.starts_with("diff --git ") {
            flush_hunk(
                &mut hunks,
                &file_headers,
                &mut cur_header,
                cur_meta,
                &mut cur_lines,
                &mut cur_raw,
            );
            file_headers.clear();
            file_headers.push(raw_line.to_owned());
            continue;
        }

        if cur_header.is_none() {
            // File headers (`--- `, `+++ `, `index `, mode/rename metadata) are only valid
            // BEFORE the first `@@` hunk header; inside hunk bodies `--- ` is a deleted `-- `
            // line (e.g. SQL/Lua/Haskell comment) and `+++ ` is an added `++ ` line.
            if raw_line.starts_with("index ")
                || raw_line.starts_with("--- ")
                || raw_line.starts_with("+++ ")
                || raw_line.starts_with("new file mode ")
                || raw_line.starts_with("deleted file mode ")
                || raw_line.starts_with("old mode ")
                || raw_line.starts_with("new mode ")
                || raw_line.starts_with("rename from ")
                || raw_line.starts_with("rename to ")
                || raw_line.starts_with("copy from ")
                || raw_line.starts_with("copy to ")
                || raw_line.starts_with("similarity index ")
                || raw_line.starts_with("dissimilarity index ")
            {
                file_headers.push(raw_line.to_owned());
            }
            continue;
        }

        cur_raw.push(raw_line.to_owned());
        let mut st = CodeState::default();
        if let Some(body) = raw_line.strip_prefix('+') {
            let display_body = body.strip_suffix('\r').unwrap_or(body);
            added_lines += 1;
            let tokens = highlight_single_line(&language, display_body, &mut st);
            cur_lines.push(DiffHunkLineDto {
                kind: "add".to_owned(),
                old_line: None,
                new_line: Some(new_ln),
                text: display_body.to_owned(),
                tokens,
            });
            new_ln += 1;
        } else if let Some(body) = raw_line.strip_prefix('-') {
            let display_body = body.strip_suffix('\r').unwrap_or(body);
            removed_lines += 1;
            let tokens = highlight_single_line(&language, display_body, &mut st);
            cur_lines.push(DiffHunkLineDto {
                kind: "del".to_owned(),
                old_line: Some(old_ln),
                new_line: None,
                text: display_body.to_owned(),
                tokens,
            });
            old_ln += 1;
        } else if let Some(body) = raw_line.strip_prefix(' ') {
            let display_body = body.strip_suffix('\r').unwrap_or(body);
            let tokens = highlight_single_line(&language, display_body, &mut st);
            cur_lines.push(DiffHunkLineDto {
                kind: "context".to_owned(),
                old_line: Some(old_ln),
                new_line: Some(new_ln),
                text: display_body.to_owned(),
                tokens,
            });
            old_ln += 1;
            new_ln += 1;
        } else {
            let display_text = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            cur_lines.push(DiffHunkLineDto {
                kind: "meta".to_owned(),
                old_line: None,
                new_line: None,
                text: display_text.to_owned(),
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
    let mut args = vec![
        "apply",
        "--unidiff-zero",
        "--recount",
        "--whitespace=nowarn",
    ];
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

fn validate_worktree_path(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.contains('\0') {
        return Err(format!("EINVAL: unsafe worktree path '{trimmed}'"));
    }
    Ok(trimmed)
}

fn validate_gh_repo_name(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.starts_with('/')
        || trimmed.ends_with('/')
        || trimmed.contains("..")
        || trimmed.contains('\0')
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
    {
        return Err(format!("EINVAL: unsafe repository name '{trimmed}'"));
    }
    Ok(trimmed)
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
            let target_raw = worktree_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "EINVAL: worktree destination path is required".to_owned())?;
            let target = validate_worktree_path(target_raw)?;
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
                args.push("--");
                args.push(target);
            } else {
                args.push("--");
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
            let target_raw = worktree_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "EINVAL: worktree path is required to remove".to_owned())?;
            let target = validate_worktree_path(target_raw)?;
            let mut args = vec!["worktree", "remove"];
            if force {
                args.push("--force");
            }
            args.push("--");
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
    canonicalize_clean(&dest_path).map_err(|e| format!("Cloned directory cannot be resolved: {e}"))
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

struct PreparedDraftAi {
    commit_req: brulion_ai::Request,
    pr_req: brulion_ai::Request,
    fallback: GitPrResultDto,
}

fn prepare_draft_ai_blocking(
    canonical_root: &Path,
    base_branch: Option<&str>,
    head_branch: Option<&str>,
    gh_available: bool,
) -> Result<PreparedDraftAi, String> {
    let status = compute_git_status(canonical_root)?;
    let head = head_branch
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_git_ref)
        .transpose()?
        .unwrap_or_else(|| status.branch.clone());
    let base = base_branch
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_git_ref)
        .transpose()?
        .unwrap_or_else(|| "main".to_owned());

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

    let commit_req = build_commit_request(&head, &working_diff);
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
        patch: working_diff,
        pull_request_template: template,
        conversation: String::new(),
    };
    let pr_req = build_pr_request(&range);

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

    let changed_count = status.staged.len() + status.unstaged.len() + status.untracked.len();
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
    let fallback = GitPrResultDto {
        ok: true,
        action: "draft_ai".to_owned(),
        message: "Drafted commit & PR text via brulion-codeai (local summary)".to_owned(),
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
    };

    Ok(PreparedDraftAi {
        commit_req,
        pr_req,
        fallback,
    })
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
            let prepared =
                prepare_draft_ai_blocking(canonical_root, base_branch, head_branch, gh_available)?;
            Ok(prepared.fallback)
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
            if let Some(raw_name) = title.map(str::trim).filter(|s| !s.is_empty()) {
                let safe_name = validate_gh_repo_name(raw_name)?;
                args.push("--");
                args.push(safe_name);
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
    let compiled_regex = if use_regex {
        Some(
            RegexBuilder::new(trimmed)
                .case_insensitive(!case_sensitive)
                .size_limit(2 * 1024 * 1024)
                .build()
                .map_err(|e| format!("EINVAL: invalid regular expression: {e}"))?,
        )
    } else if !case_sensitive {
        // Compile escaped literal with case-insensitive matching so match byte offsets are always
        // valid UTF-8 char boundaries directly on `line` (avoiding panics when `to_lowercase()`
        // changes byte length, e.g. Turkish `İ` U+0130).
        Some(
            RegexBuilder::new(&regex::escape(trimmed))
                .case_insensitive(true)
                .size_limit(2 * 1024 * 1024)
                .build()
                .map_err(|e| format!("EINVAL: cannot build search matcher: {e}"))?,
        )
    } else {
        None
    };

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
            let found = if let Some(ref re) = compiled_regex {
                re.find(line).map(|m| (m.start(), m.end()))
            } else {
                line.find(trimmed).map(|pos| (pos, pos + trimmed.len()))
            };

            if let Some((byte_start, byte_end)) = found {
                let (text, column, length) =
                    search_match_snippet_and_utf16_span(line, byte_start, byte_end);
                matches.push(CodeSearchMatchDto {
                    path: rel.clone(),
                    line: idx + 1,
                    column,
                    length,
                    text,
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

/// Computes a bounded preview snippet (`<= 240` Unicode scalar values) together with 1-based
/// UTF-16 `column` and UTF-16 `length` matching JS `String.prototype.slice(column - 1, column - 1 + length)`.
fn search_match_snippet_and_utf16_span(
    line: &str,
    byte_start: usize,
    byte_end: usize,
) -> (String, usize, usize) {
    const MAX_SNIPPET_CHARS: usize = 240;
    const WINDOW_THRESHOLD_CHARS: usize = 200;
    const WINDOW_LEAD_CHARS: usize = 80;

    let safe_start = byte_start.min(line.len());
    let safe_end = byte_end.min(line.len()).max(safe_start);
    let match_start_char = line[..safe_start].chars().count();

    let (text, col_utf16) = if match_start_char < WINDOW_THRESHOLD_CHARS {
        let snippet: String = line.chars().take(MAX_SNIPPET_CHARS).collect();
        let col_utf16 = line[..safe_start].encode_utf16().count();
        (snippet, col_utf16)
    } else {
        let window_start_char = match_start_char.saturating_sub(WINDOW_LEAD_CHARS);
        let win_start_byte = line
            .char_indices()
            .nth(window_start_char)
            .map_or(0, |(b, _)| b);
        let mut snippet = String::from("…");
        snippet.extend(line[win_start_byte..].chars().take(MAX_SNIPPET_CHARS - 1));
        let col_utf16 = 1 + line[win_start_byte..safe_start].encode_utf16().count();
        (snippet, col_utf16)
    };

    let text_utf16_len = text.encode_utf16().count();
    let raw_len_utf16 = line[safe_start..safe_end].encode_utf16().count().max(1);
    let length = raw_len_utf16
        .min(text_utf16_len.saturating_sub(col_utf16))
        .max(1);

    (text, col_utf16 + 1, length)
}

/// Reads at most `MAX_HIGHLIGHT_BYTES` of the regular file at `path` for the file viewer, and
/// whether the file goes on past them.
///
/// Refuses anything but a regular file before opening it: opening a FIFO for reading blocks in
/// `open()` until a writer appears, and a device node or socket has no end to read to. Never holds
/// more than `MAX_HIGHLIGHT_BYTES + 1` bytes, however large the file is. When the cut falls inside a
/// multi-byte UTF-8 character, its leading bytes are dropped rather than shown as U+FFFD.
fn read_highlight_prefix(path: &Path, rel: &str) -> Result<(Vec<u8>, bool), String> {
    let not_a_file = || format!("Cannot show '{rel}': not a regular file");
    let meta = fs::metadata(path).map_err(|e| format!("Cannot stat '{rel}': {e}"))?;
    if !meta.is_file() {
        return Err(not_a_file());
    }
    let file = fs::File::open(path).map_err(|e| format!("Cannot read '{rel}': {e}"))?;
    // The path may have been swapped for something else between the check and the open.
    let opened = file
        .metadata()
        .map_err(|e| format!("Cannot stat '{rel}': {e}"))?;
    if !opened.is_file() {
        return Err(not_a_file());
    }
    let limit = MAX_HIGHLIGHT_BYTES.saturating_add(1);
    let capacity = usize::try_from(opened.len().min(limit)).unwrap_or(0);
    let mut buf = Vec::with_capacity(capacity);
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Cannot read '{rel}': {e}"))?;
    let max = usize::try_from(MAX_HIGHLIGHT_BYTES).unwrap_or(usize::MAX);
    let truncated = buf.len() > max;
    if truncated {
        buf.truncate(max);
        if let Err(err) = std::str::from_utf8(&buf)
            && err.error_len().is_none()
        {
            // An incomplete character at the very end: the rest of it lies past the limit.
            buf.truncate(err.valid_up_to());
        }
    }
    Ok((buf, truncated))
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
    let (raw, truncated) = read_highlight_prefix(&canonical, &rel)?;
    let text = String::from_utf8_lossy(&raw);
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
                && (project.is_empty() || !project.to_lowercase().contains(flt))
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
                let parsed = parse_thread_time(raw)
                    .ok_or_else(|| format!("EINVAL: invalid snooze date/time '{raw}'"))?;
                Some(parsed)
            } else {
                let p = preset
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("1h");
                let computed = snooze_end(p, &now)
                    .ok_or_else(|| format!("EINVAL: unknown snooze preset '{p}'"))?;
                Some(computed)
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

const MAX_PROJECT_CONFIG_BYTES: u64 = 256 * 1024;
const MAX_CONFIG_SCRIPTS: usize = 50;

fn clean_script_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect()
}

fn script_slug(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        let mapped = match ch {
            'ą' | 'Ą' => Some('a'),
            'ć' | 'Ć' => Some('c'),
            'ę' | 'Ę' => Some('e'),
            'ł' | 'Ł' => Some('l'),
            'ń' | 'Ń' => Some('n'),
            'ó' | 'Ó' => Some('o'),
            'ś' | 'Ś' => Some('s'),
            'ź' | 'Ź' | 'ż' | 'Ż' => Some('z'),
            c if c.is_ascii_alphanumeric() => Some(c.to_ascii_lowercase()),
            _ => None,
        };
        if let Some(c) = mapped {
            out.push(c);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "script".to_owned()
    } else {
        trimmed
    }
}

fn load_config_scripts_into(
    path: &Path,
    source_label: &str,
    id_prefix: &str,
    seen_names: &mut std::collections::BTreeSet<String>,
    scripts: &mut Vec<CodeScriptEntryDto>,
) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if !meta.is_file() || meta.len() > MAX_PROJECT_CONFIG_BYTES {
        return;
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return;
    };
    let Some(arr) = val.get("scripts").and_then(|v| v.as_array()) else {
        return;
    };
    let mut added = 0usize;
    for entry in arr {
        if added >= MAX_CONFIG_SCRIPTS {
            break;
        }
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let Some(raw_name) = obj.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(raw_cmd) = obj.get("command").and_then(|v| v.as_str()) else {
            continue;
        };
        let name = clean_script_name(raw_name);
        let command = raw_cmd.trim().to_owned();
        if name.is_empty() || command.is_empty() || command.encode_utf16().count() > 4000 {
            continue;
        }
        let lowered = name.to_lowercase();
        if !seen_names.insert(lowered) {
            continue;
        }
        let preview_url = obj
            .get("previewUrl")
            .and_then(|v| v.as_str())
            .and_then(crate::platform_desktop::normalize_preview_url);
        let auto_open_preview = preview_url.is_some()
            && obj
                .get("autoOpenPreview")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        let base_id = format!("{id_prefix}-{}", script_slug(&name));
        let mut id = base_id.clone();
        let mut suffix = 2usize;
        while scripts.iter().any(|existing| existing.id == id) {
            id = format!("{base_id}-{suffix}");
            suffix += 1;
        }
        scripts.push(CodeScriptEntryDto {
            id,
            name,
            command,
            source: source_label.to_owned(),
            preview_url,
            auto_open_preview,
        });
        added += 1;
    }
}

pub fn code_scripts_load_blocking(canonical_root: &Path) -> Result<CodeScriptsResultDto, String> {
    let mut scripts: Vec<CodeScriptEntryDto> = Vec::new();
    let mut seen_names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    // 1. Editable project scripts in `.brulion/scripts.json` (highest priority; overrides `t3.json`)
    let custom_path = canonical_root.join(".brulion").join("scripts.json");
    if let Ok(raw) = fs::read_to_string(&custom_path)
        && let Ok(parsed) = serde_json::from_str::<PersistedScriptsFile>(&raw)
    {
        for mut s in parsed.scripts {
            s.source = "project".to_owned();
            s.preview_url = s
                .preview_url
                .as_deref()
                .and_then(crate::platform_desktop::normalize_preview_url);
            if s.preview_url.is_none() {
                s.auto_open_preview = false;
            }
            if !s.name.trim().is_empty() {
                seen_names.insert(s.name.trim().to_lowercase());
            }
            scripts.push(s);
        }
    }

    // 2. Read-only `t3.json` project config scripts (never written by Brulion)
    load_config_scripts_into(
        &canonical_root.join("t3.json"),
        "t3.json",
        "t3",
        &mut seen_names,
        &mut scripts,
    );

    // 3. Optional read-only `.brulion/code.json` project config scripts
    load_config_scripts_into(
        &canonical_root.join(".brulion").join("code.json"),
        ".brulion/code.json",
        "codecfg",
        &mut seen_names,
        &mut scripts,
    );

    // 4. Discover `package.json` scripts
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
                    preview_url: None,
                    auto_open_preview: false,
                });
            }
        }
    }

    // 5. Discover Cargo workspace if Cargo.toml exists
    if canonical_root.join("Cargo.toml").is_file() {
        scripts.push(CodeScriptEntryDto {
            id: "cargo-test".to_owned(),
            name: "cargo test".to_owned(),
            command: "cargo test".to_owned(),
            source: "Cargo.toml".to_owned(),
            preview_url: None,
            auto_open_preview: false,
        });
    }

    Ok(CodeScriptsResultDto { scripts })
}

fn is_editable_script_source(source: &str) -> bool {
    let trimmed = source.trim();
    trimmed.is_empty() || trimmed == "project" || trimmed == "brulion"
}

pub fn code_scripts_save_blocking(
    canonical_root: &Path,
    scripts: Vec<CodeScriptEntryDto>,
) -> Result<CodeScriptsResultDto, String> {
    let dir = canonical_root.join(".brulion");
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create .brulion folder: {e}"))?;
    let mut custom_only: Vec<CodeScriptEntryDto> = Vec::new();
    for mut s in scripts {
        if !is_editable_script_source(&s.source)
            || s.name.trim().is_empty()
            || s.command.trim().is_empty()
        {
            continue;
        }
        s.source = "project".to_owned();
        if let Some(raw_url) = s.preview_url.take() {
            if raw_url.trim().is_empty() {
                s.preview_url = None;
                s.auto_open_preview = false;
            } else {
                let normalized = crate::platform_desktop::normalize_preview_url(&raw_url)
                    .ok_or_else(|| {
                        format!(
                            "EINVAL: script '{}' has an invalid previewUrl (only http:// and https:// URLs with a host are allowed)",
                            s.name.trim()
                        )
                    })?;
                s.preview_url = Some(normalized);
            }
        } else {
            s.auto_open_preview = false;
        }
        custom_only.push(s);
    }
    let payload = PersistedScriptsFile {
        scripts: custom_only,
    };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|e| format!("Failed serializing scripts.json: {e}"))?;
    fs::write(dir.join("scripts.json"), json)
        .map_err(|e| format!("Cannot save .brulion/scripts.json: {e}"))?;
    code_scripts_load_blocking(canonical_root)
}

fn is_executable_file_path(path: &Path) -> bool {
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

fn find_program_on_path(bin: &str) -> Option<PathBuf> {
    let trimmed = bin.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path_var) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path_var));
    }
    if let Ok(home) = env::var("HOME").or_else(|_| env::var("USERPROFILE"))
        && !home.is_empty()
    {
        let agy_bin = PathBuf::from(home)
            .join(".antigravity")
            .join("antigravity")
            .join("bin");
        if !dirs.contains(&agy_bin) {
            dirs.push(agy_bin);
        }
    }
    for dir in dirs {
        let candidate = dir.join(trimmed);
        if is_executable_file_path(&candidate) {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            for ext in [".exe", ".cmd", ".bat"] {
                let win_candidate = dir.join(format!("{trimmed}{ext}"));
                if is_executable_file_path(&win_candidate) {
                    return Some(win_candidate);
                }
            }
        }
    }
    None
}

fn program_on_path(bin: &str) -> bool {
    find_program_on_path(bin).is_some()
}

pub fn detect_available_ides() -> Vec<CodeIdeOptionDto> {
    vec![
        CodeIdeOptionDto {
            id: "antigravity".to_owned(),
            label: "Antigravity".to_owned(),
            available: program_on_path("agy") || program_on_path("antigravity"),
        },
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

fn resolve_ide_target_path(
    canonical_root: &Path,
    relative_path: Option<&str>,
) -> Result<PathBuf, String> {
    let canon_root = fs::canonicalize(canonical_root)
        .map_err(|e| format!("ENOENT: project root invalid: {e}"))?;
    let target_path = if let Some(rel) = relative_path.map(str::trim).filter(|s| !s.is_empty()) {
        if rel.starts_with('-') {
            return Err(format!("EINVAL: unsafe path '{rel}'"));
        }
        let safe = validate_repo_relative_path(rel)?;
        let joined = canon_root.join(&safe);
        let canonical_target = fs::canonicalize(&joined)
            .map_err(|e| format!("ENOENT: cannot access '{safe}': {e}"))?;
        if !canonical_target.starts_with(&canon_root) {
            return Err(format!("EACCES: path escapes project root: {safe}"));
        }
        canonical_target
    } else {
        canon_root
    };
    let target_path = strip_windows_verbatim_prefix(target_path);
    if target_path.to_string_lossy().starts_with('-') {
        return Err("EINVAL: unsafe target path starting with '-'".to_owned());
    }
    Ok(target_path)
}

/// The operating system whose "open with the system default" launcher is planned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostOs {
    Windows,
    MacOs,
    OtherUnix,
}

impl HostOs {
    fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::OtherUnix
        }
    }
}

/// How "System default" opens a project path.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SystemOpenPlan {
    /// Spawn `program` with `args` directly (no shell in between).
    Spawn {
        program: &'static str,
        args: Vec<String>,
    },
    /// Hand the path to the OS shell API (`ShellExecuteExW` on Windows, through
    /// `tauri_plugin_opener::open_path`), never through `cmd.exe`.
    ShellExecute { path: String },
}

/// Plans the "System default" launcher for `target` on `os`.
///
/// Windows never goes through `cmd /C start "" <path>`: `cmd.exe` re-parses its command line,
/// so a file named `x&calc` or `%PATH%` would run a command or expand a variable (Rust quotes
/// only arguments holding spaces or tabs, and its batch-file escaping does not cover `cmd`).
fn system_open_plan(os: HostOs, target: &str) -> SystemOpenPlan {
    match os {
        HostOs::Windows => SystemOpenPlan::ShellExecute {
            path: target.to_owned(),
        },
        HostOs::MacOs => SystemOpenPlan::Spawn {
            program: "open",
            args: vec![target.to_owned()],
        },
        HostOs::OtherUnix => SystemOpenPlan::Spawn {
            program: "xdg-open",
            args: vec![target.to_owned()],
        },
    }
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

    let target_path = resolve_ide_target_path(canonical_root, relative_path)?;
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
        "antigravity" | "agy" => {
            let bin = find_program_on_path("agy")
                .or_else(|| find_program_on_path("antigravity"))
                .unwrap_or_else(|| PathBuf::from("agy"));
            let mut c = Command::new(bin);
            if let Some(ln) = line {
                c.arg("--goto").arg(format!("{target_str}:{ln}"));
            } else {
                c.arg(&target_str);
            }
            c
        }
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
        _ => match system_open_plan(HostOs::current(), &target_str) {
            SystemOpenPlan::Spawn { program, args } => {
                let mut c = Command::new(program);
                c.args(args);
                c
            }
            SystemOpenPlan::ShellExecute { path } => {
                tauri_plugin_opener::open_path(&path, None::<&str>)
                    .map_err(|e| format!("Failed opening '{chosen}': {e}"))?;
                return Ok(CodeOpenIdeResultDto {
                    ok: true,
                    ide: chosen.clone(),
                    message: format!("Opened in {chosen}"),
                    available_ides,
                });
            }
        },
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

fn clone_and_optionally_register(
    state: &mut crate::code_mode::CodeModeState,
    url: &str,
    destination_dir: &str,
    name: Option<&str>,
    add_project: bool,
) -> Result<CodeProjectDto, String> {
    let cloned_root = git_clone_blocking(url, destination_dir)?;
    let root_str = normalize_root_str(&cloned_root.to_string_lossy());
    let status = compute_git_status(&cloned_root).ok();
    let dirty_count = status
        .as_ref()
        .map(|s| s.staged.len() + s.unstaged.len() + s.untracked.len())
        .unwrap_or(0);
    if add_project {
        let record = state.add_project(&root_str, name)?;
        Ok(CodeProjectDto {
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
    } else {
        let derived_name = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                cloned_root
                    .file_name()
                    .and_then(std::ffi::OsStr::to_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| root_str.clone());
        Ok(CodeProjectDto {
            id: String::new(),
            name: derived_name,
            root_path: root_str,
            added_at: String::new(),
            is_git_repo: status.as_ref().is_some_and(|s| s.is_git_repo),
            current_branch: status
                .as_ref()
                .map(|s| s.branch.clone())
                .unwrap_or_default(),
            dirty_count,
        })
    }
}

#[tauri::command]
pub async fn code_git_clone<R: Runtime>(
    app: AppHandle<R>,
    url: String,
    destination_dir: String,
    name: Option<String>,
    add_project: Option<bool>,
) -> Result<CodeProjectDto, String> {
    let state_arc = app.state::<CodeModeRuntime>().state_arc();
    let should_add = add_project.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        clone_and_optionally_register(
            &mut guard,
            &url,
            &destination_dir,
            name.as_deref(),
            should_add,
        )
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
    if action.trim().eq_ignore_ascii_case("draft_ai") {
        let app_for_ai = app.clone();
        let base_for_work = base_branch.clone();
        let head_for_work = head_branch.clone();
        let prepared = tauri::async_runtime::spawn_blocking(move || {
            let root = {
                let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                guard.resolve_project_root(&project_id)?
            };
            prepare_draft_ai_blocking(
                &root,
                base_for_work.as_deref(),
                head_for_work.as_deref(),
                gh_is_available(),
            )
        })
        .await
        .map_err(|e| format!("Git PR draft task failed: {e}"))??;

        let ai_cfg = {
            let backend_state = app_for_ai.state::<Mutex<AppBackend>>();
            let backend = backend_state.lock().unwrap_or_else(|e| e.into_inner());
            backend.ai_config()
        };
        if ai_cfg.provider != AiProviderKind::None {
            let pr_res =
                crate::ai::execute_raw_ai_request(&app_for_ai, &ai_cfg, &prepared.pr_req).await;
            let commit_res =
                crate::ai::execute_raw_ai_request(&app_for_ai, &ai_cfg, &prepared.commit_req).await;

            let mut merged = prepared.fallback;
            let mut used_ai = false;
            if pr_res.ok && !pr_res.text.trim().is_empty() {
                let parsed = read_pull_request(&pr_res.text);
                if !parsed.title.is_empty() {
                    merged.drafted_title = Some(parsed.title);
                    used_ai = true;
                }
                if !parsed.body.is_empty() {
                    merged.drafted_body = Some(parsed.body);
                    used_ai = true;
                }
            }
            if commit_res.ok && !commit_res.text.trim().is_empty() {
                let clean_commit = commit_res
                    .text
                    .trim()
                    .trim_matches('`')
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                if !clean_commit.is_empty() {
                    merged.drafted_commit = Some(clean_commit);
                    used_ai = true;
                }
            }
            if used_ai {
                merged.message = format!(
                    "Drafted commit & PR text via configured AI provider ({})",
                    pr_res.model
                );
            }
            return Ok(merged);
        }
        return Ok(prepared.fallback);
    }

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

/// Opens a validated `http(s)` script `previewUrl` in a dedicated, IPC-isolated in-app desktop
/// `WebviewWindow` (`#[cfg(desktop)]`) or returns a clean fallback signal on mobile (`#[cfg(mobile)]`).
///
/// Async command so `WebviewWindowBuilder::build()` never deadlocks WebView2 on Windows.
#[tauri::command]
pub async fn code_open_preview_window<R: Runtime>(
    app: AppHandle<R>,
    url: String,
    title: Option<String>,
) -> Result<crate::platform_desktop::CodeOpenPreviewResultDto, String> {
    crate::platform_desktop::open_code_preview_window(&app, &url, title.as_deref())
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

    fn write_sized(path: &Path, size: usize) {
        let line = b"let x = 1; // zazolc\n";
        let mut buf = Vec::with_capacity(size);
        while buf.len() < size {
            let take = line.len().min(size - buf.len());
            buf.extend_from_slice(&line[..take]);
        }
        fs::write(path, buf).expect("write sized file");
    }

    fn highlighted_len(hi: &CodeHighlightedFileDto) -> usize {
        hi.lines.iter().map(|l| l.text.len()).sum::<usize>()
    }

    #[test]
    fn file_highlight_truncation_is_exact_at_the_limit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let max = usize::try_from(MAX_HIGHLIGHT_BYTES).expect("limit fits usize");
        for (name, size, truncated) in [
            ("below.rs", max - 1, false),
            ("exact.rs", max, false),
            ("above.rs", max + 1, true),
        ] {
            write_sized(&dir.path().join(name), size);
            let hi = file_highlight_blocking(dir.path(), name).expect("highlight");
            assert_eq!(hi.truncated, truncated, "{name} ({size} bytes)");
            assert!(highlighted_len(&hi) <= max, "{name}");
        }
    }

    #[test]
    fn file_highlight_cuts_cleanly_inside_a_polish_character() {
        let dir = tempfile::tempdir().expect("tempdir");
        let max = usize::try_from(MAX_HIGHLIGHT_BYTES).expect("limit fits usize");
        let polish = "zażółć gęślą jaźń — ąćęłńóśźż\n";
        // Multi-byte characters straddling the limit: "ż" (2 bytes) and "—" (3 bytes),
        // cut after their first byte, and "—" also after its second byte.
        for (marker, cut_after) in [("ż", 1usize), ("—", 1), ("—", 2)] {
            let start = polish.find(marker).expect("marker");
            // Short ASCII lines, ending with a newline, up to the Polish line.
            let mut buf = vec![b'a'; max - start - cut_after];
            for i in (79..buf.len()).step_by(80) {
                buf[i] = b'\n';
            }
            let last = buf.len() - 1;
            buf[last] = b'\n';
            buf.extend_from_slice(polish.as_bytes());
            buf.extend_from_slice(polish.as_bytes());
            assert!(buf.len() > max);
            assert!(
                std::str::from_utf8(&buf[..max]).is_err(),
                "the limit must cut a character"
            );
            fs::write(dir.path().join("zażółć.txt"), &buf).expect("write");
            let hi = file_highlight_blocking(dir.path(), "zażółć.txt").expect("highlight");
            assert!(hi.truncated, "{marker}/{cut_after}");
            let text: String = hi.lines.iter().map(|l| l.text.as_str()).collect();
            assert!(
                !text.contains('\u{FFFD}'),
                "a character cut at the limit shows up as U+FFFD ({marker}/{cut_after})"
            );
            assert!(highlighted_len(&hi) <= max);
            let last = &hi.lines.last().expect("lines").text;
            assert!(polish.starts_with(last.as_str()), "{last:?}");
        }
    }

    #[test]
    fn file_highlight_reads_a_polish_source_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join("zażółć.rs"),
            "// zażółć gęślą jaźń\nfn ąćę() -> &'static str {\n    \"ąćęłńóśźż\"\n}\n",
        )
        .expect("write");
        let hi = file_highlight_blocking(dir.path(), "zażółć.rs").expect("highlight");
        assert_eq!(hi.language, "rust");
        assert!(!hi.truncated);
        assert_eq!(hi.total_lines, 4);
        assert_eq!(hi.lines[0].text, "// zażółć gęślą jaźń");
        assert!(hi.lines[2].text.contains("ąćęłńóśźż"));
    }

    #[test]
    fn file_highlight_refuses_a_directory_and_shows_binary_lossily() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir(dir.path().join("katalog")).expect("mkdir");
        let err = file_highlight_blocking(dir.path(), "katalog").expect_err("directory");
        assert!(err.contains("katalog"), "{err}");
        fs::write(
            dir.path().join("blob.bin"),
            [0u8, 159, 146, 150, 0xff, b'\n', b'a'],
        )
        .expect("write");
        let hi = file_highlight_blocking(dir.path(), "blob.bin").expect("binary");
        assert!(!hi.truncated);
        assert_eq!(hi.total_lines, 2);
    }

    /// Peak resident memory of this process in KiB (Linux only).
    #[cfg(target_os = "linux")]
    fn peak_rss_kib() -> u64 {
        let status = fs::read_to_string("/proc/self/status").expect("status");
        status
            .lines()
            .find_map(|l| l.strip_prefix("VmHWM:"))
            .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
            .expect("VmHWM")
    }

    #[test]
    fn file_highlight_reads_only_a_prefix_of_a_sparse_2_gib_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("huge.log");
        let file = fs::File::create(&path).expect("create");
        file.set_len(2 * 1024 * 1024 * 1024).expect("set_len");
        drop(file);
        #[cfg(target_os = "linux")]
        let before = peak_rss_kib();
        let started = Instant::now();
        let hi = file_highlight_blocking(dir.path(), "huge.log").expect("highlight");
        let elapsed = started.elapsed();
        assert!(hi.truncated);
        let max = usize::try_from(MAX_HIGHLIGHT_BYTES).expect("limit fits usize");
        assert!(highlighted_len(&hi) <= max);
        #[cfg(target_os = "linux")]
        {
            let grown_kib = peak_rss_kib().saturating_sub(before);
            assert!(
                grown_kib < 256 * 1024,
                "highlighting a 2 GiB file raised peak memory by {grown_kib} KiB"
            );
        }
        assert!(elapsed < Duration::from_secs(10), "took {elapsed:?}");
    }

    #[cfg(unix)]
    #[test]
    fn file_highlight_refuses_a_fifo_without_blocking() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fifo = dir.path().join("rura");
        let status = Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
        assert!(status.success());
        let root = dir.path().to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(file_highlight_blocking(&root, "rura"));
        });
        let outcome = rx.recv_timeout(Duration::from_secs(2));
        if outcome.is_err() {
            // Unblock the reader stuck in open()/read() before failing.
            drop(fs::OpenOptions::new().write(true).open(&fifo));
        }
        let result = outcome.expect("file_highlight_blocking hung on a FIFO");
        let err = result.expect_err("a FIFO is not a file to show");
        assert!(err.contains("rura"), "{err}");
    }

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
                preview_url: None,
                auto_open_preview: false,
            }],
        )
        .expect("save scripts");
        assert!(saved.scripts.iter().any(|s| s.name == "Check all"));
        assert!(saved.scripts.iter().any(|s| s.name == "npm run dev"));
    }

    #[test]
    fn scripts_save_roundtrips_preview_url_and_rejects_unsafe_schemes() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join("t3.json"),
            r#"{"scripts":[{"name":"Dev","command":"pnpm dev","previewUrl":"http://localhost:3000","autoOpenPreview":false}]}"#,
        )
        .expect("write t3.json");
        let brulion_dir = dir.path().join(".brulion");
        fs::create_dir_all(&brulion_dir).expect("mkdir .brulion");
        fs::write(
            brulion_dir.join("code.json"),
            r#"{"scripts":[{"name":"Storybook","command":"npm run storybook","previewUrl":"http://127.0.0.1:6006/","autoOpenPreview":true}]}"#,
        )
        .expect("write .brulion/code.json");

        // Valid save persists previewUrl + autoOpenPreview and overrides t3.json script of same name.
        let saved = code_scripts_save_blocking(
            dir.path(),
            vec![CodeScriptEntryDto {
                id: "s-dev".to_owned(),
                name: "Dev".to_owned(),
                command: "npm run dev".to_owned(),
                source: "project".to_owned(),
                preview_url: Some("  HTTP://127.0.0.1:5173/app  ".to_owned()),
                auto_open_preview: true,
            }],
        )
        .expect("save valid previewUrl");

        let dev_entries: Vec<_> = saved
            .scripts
            .iter()
            .filter(|s| s.name.eq_ignore_ascii_case("dev"))
            .collect();
        assert_eq!(dev_entries.len(), 1, "project script overrides t3.json");
        assert_eq!(dev_entries[0].source, "project");
        assert_eq!(
            dev_entries[0].preview_url.as_deref(),
            Some("http://127.0.0.1:5173/app")
        );
        assert!(dev_entries[0].auto_open_preview);

        let storybook = saved
            .scripts
            .iter()
            .find(|s| s.name == "Storybook")
            .expect(".brulion/code.json script");
        assert_eq!(storybook.source, ".brulion/code.json");
        assert_eq!(
            storybook.preview_url.as_deref(),
            Some("http://127.0.0.1:6006/")
        );
        assert!(storybook.auto_open_preview);

        // Unsafe schemes & control characters are rejected on save.
        for bad in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,<script>alert(1)</script>",
            "tauri://localhost",
            "asset://localhost/note.md",
            "http:///empty-host",
            "http://127.0.0.1:3000/\r\n",
            "http://tauri.localhost/",
        ] {
            let err = code_scripts_save_blocking(
                dir.path(),
                vec![CodeScriptEntryDto {
                    id: "bad".to_owned(),
                    name: "Evil".to_owned(),
                    command: "echo hi".to_owned(),
                    source: "project".to_owned(),
                    preview_url: Some(bad.to_owned()),
                    auto_open_preview: true,
                }],
            )
            .expect_err(&format!("expected rejection for {bad:?}"));
            assert!(
                err.starts_with("EINVAL:"),
                "unexpected err for {bad:?}: {err}"
            );
        }
    }

    #[test]
    fn scripts_load_preserves_preview_url_from_scripts_json_and_t3_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        let brulion_dir = dir.path().join(".brulion");
        fs::create_dir_all(&brulion_dir).expect("mkdir .brulion");
        fs::write(
            brulion_dir.join("scripts.json"),
            r#"{
              "scripts": [
                {
                  "id": "s-dev",
                  "name": "Dev żółw",
                  "command": "npm run dev",
                  "source": "project",
                  "previewUrl": "http://127.0.0.1:5173/app",
                  "autoOpenPreview": true
                },
                {
                  "id": "s-bad",
                  "name": "Bad URL",
                  "command": "echo hi",
                  "source": "project",
                  "previewUrl": "javascript:alert(1)",
                  "autoOpenPreview": true
                }
              ]
            }"#,
        )
        .expect("write scripts.json");
        fs::write(
            dir.path().join("t3.json"),
            r#"{
              "scripts": [
                {
                  "name": "Docs",
                  "command": "npm run docs",
                  "previewUrl": "https://docs.example.test/guide",
                  "autoOpenPreview": true
                },
                {
                  "name": "Unsafe File",
                  "command": "echo nope",
                  "previewUrl": "file:///etc/passwd",
                  "autoOpenPreview": true
                }
              ]
            }"#,
        )
        .expect("write t3.json");

        let loaded = code_scripts_load_blocking(dir.path()).expect("load scripts");
        let json = serde_json::to_value(&loaded).expect("serialize");
        let arr = json["scripts"].as_array().expect("scripts array");

        let dev = arr
            .iter()
            .find(|s| s["name"] == "Dev żółw")
            .expect("dev script");
        assert_eq!(dev["previewUrl"], "http://127.0.0.1:5173/app");
        assert_eq!(dev["autoOpenPreview"], true);

        let bad = arr
            .iter()
            .find(|s| s["name"] == "Bad URL")
            .expect("bad script");
        assert!(bad.get("previewUrl").is_none() || bad["previewUrl"].is_null());
        assert_ne!(bad["autoOpenPreview"], true);

        let docs = arr
            .iter()
            .find(|s| s["name"] == "Docs")
            .expect("t3.json docs script");
        assert_eq!(docs["source"], "t3.json");
        assert_eq!(docs["previewUrl"], "https://docs.example.test/guide");
        assert_eq!(docs["autoOpenPreview"], true);

        let unsafe_file = arr
            .iter()
            .find(|s| s["name"] == "Unsafe File")
            .expect("t3.json unsafe script");
        assert!(unsafe_file.get("previewUrl").is_none() || unsafe_file["previewUrl"].is_null());
        assert_ne!(unsafe_file["autoOpenPreview"], true);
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

    #[test]
    fn git_diff_base_treats_glob_filename_literally() {
        if Command::new("git").arg("--version").status().is_err() {
            return;
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.name", "Test"][..],
            &["config", "user.email", "t@example.com"][..],
            &["config", "commit.gpgsign", "false"][..],
        ] {
            let out = run_cmd("git", Some(root), args, None, MAX_GIT_TIMEOUT).expect("git setup");
            assert_eq!(out.exit_code, 0, "git {args:?}: {}", out.stderr);
        }

        fs::create_dir_all(root.join("pages")).expect("mkdir pages");
        fs::write(root.join("pages/[id].tsx"), "export const id = 1;\n").expect("write [id]");
        fs::write(root.join("pages/i.tsx"), "export const i = 1;\n").expect("write i");
        let _ = run_cmd("git", Some(root), &["add", "."], None, MAX_GIT_TIMEOUT);
        let _ = run_cmd(
            "git",
            Some(root),
            &["commit", "-m", "init"],
            None,
            MAX_GIT_TIMEOUT,
        );

        fs::write(root.join("pages/[id].tsx"), "export const id = 2;\n").expect("edit [id]");
        fs::write(root.join("pages/i.tsx"), "export const i = 999;\n").expect("edit i");

        let diff = git_diff_base_blocking(root, "pages/[id].tsx", None, false).expect("diff base");
        assert!(diff.diff_text.contains("pages/[id].tsx"));
        assert!(
            !diff.diff_text.contains("pages/i.tsx"),
            "git_diff_base_blocking must not glob-match pages/i.tsx: {}",
            diff.diff_text
        );
        assert_eq!(diff.hunks.len(), 1);
    }

    #[test]
    fn git_hunk_stage_and_discard_preserve_crlf_bytes_with_polish_text() {
        if Command::new("git").arg("--version").status().is_err() {
            return;
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.name", "Test"][..],
            &["config", "user.email", "t@example.com"][..],
            &["config", "commit.gpgsign", "false"][..],
            &["config", "core.autocrlf", "false"][..],
            &["config", "apply.whitespace", "error"][..],
        ] {
            let out = run_cmd("git", Some(root), args, None, MAX_GIT_TIMEOUT).expect("git setup");
            assert_eq!(out.exit_code, 0, "git {args:?}: {}", out.stderr);
        }

        let original = "Zażółć gęślą jaźń\r\nDruga linia przed zmianą\r\nTrzecia linia\r\n";
        let edited = "Zażółć gęślą jaźń\r\nDruga linia po zmianie ąćęłńóśźż\r\nTrzecia linia\r\n";
        fs::write(root.join("notatka.txt"), original.as_bytes()).expect("write original CRLF");
        let _ = run_cmd(
            "git",
            Some(root),
            &["add", "--", "notatka.txt"],
            None,
            MAX_GIT_TIMEOUT,
        );
        let commit_out = run_cmd(
            "git",
            Some(root),
            &["commit", "-m", "init CRLF"],
            None,
            MAX_GIT_TIMEOUT,
        )
        .expect("commit");
        assert_eq!(commit_out.exit_code, 0, "{}", commit_out.stderr);

        fs::write(root.join("notatka.txt"), edited.as_bytes()).expect("write edited CRLF");

        let diff = git_diff_base_blocking(root, "notatka.txt", None, false).expect("diff CRLF");
        assert_eq!(diff.hunks.len(), 1);
        assert!(
            diff.hunks[0].raw_patch.contains("\r\n"),
            "raw_patch must preserve CRLF bytes: {:?}",
            diff.hunks[0].raw_patch
        );
        assert!(
            diff.hunks[0].lines.iter().all(|l| !l.text.ends_with('\r')),
            "UI display lines should strip trailing CR"
        );

        // Stage hunk into the index via `git apply --cached` and verify exact CRLF bytes in index.
        let staged = git_stage_hunk_blocking(root, &diff.hunks[0].raw_patch, false, true)
            .expect("stage CRLF hunk");
        assert!(staged.staged.iter().any(|f| f.path == "notatka.txt"));
        let index_bytes = Command::new("git")
            .args(["show", ":notatka.txt"])
            .current_dir(root)
            .output()
            .expect("git show index")
            .stdout;
        assert_eq!(
            index_bytes,
            edited.as_bytes(),
            "staged CRLF file must preserve exact \\r\\n bytes"
        );

        // Unstage hunk via `git apply --cached --reverse`.
        let unstaged = git_stage_hunk_blocking(root, &diff.hunks[0].raw_patch, true, true)
            .expect("unstage CRLF hunk");
        assert!(unstaged.staged.is_empty());

        // Discard hunk in working tree via `git apply --reverse` and verify exact CRLF bytes.
        let discarded = git_stage_hunk_blocking(root, &diff.hunks[0].raw_patch, true, false)
            .expect("discard CRLF hunk");
        assert!(discarded.unstaged.is_empty());
        assert_eq!(
            fs::read(root.join("notatka.txt")).expect("read restored CRLF"),
            original.as_bytes(),
            "discarding CRLF hunk must restore exact \\r\\n bytes"
        );

        // Also verify a CRLF file with no trailing newline on the last line (`\ No newline at end of file`).
        let no_eol_orig = "Zażółć gęślą jaźń\r\nOstatnia linia bez EOL";
        let no_eol_edit = "Zażółć gęślą jaźń\r\nZmieniona linia bez EOL";
        fs::write(root.join("no_eol.txt"), no_eol_orig.as_bytes()).expect("write no_eol");
        let _ = run_cmd(
            "git",
            Some(root),
            &["add", "--", "no_eol.txt"],
            None,
            MAX_GIT_TIMEOUT,
        );
        let commit_out2 = run_cmd(
            "git",
            Some(root),
            &["commit", "-m", "add CRLF without trailing newline"],
            None,
            MAX_GIT_TIMEOUT,
        )
        .expect("commit no_eol");
        assert_eq!(commit_out2.exit_code, 0, "{}", commit_out2.stderr);

        fs::write(root.join("no_eol.txt"), no_eol_edit.as_bytes()).expect("edit no_eol");
        let diff_no_eol =
            git_diff_base_blocking(root, "no_eol.txt", None, false).expect("diff no_eol");
        assert_eq!(diff_no_eol.hunks.len(), 1);
        git_stage_hunk_blocking(root, &diff_no_eol.hunks[0].raw_patch, false, true)
            .expect("stage no_eol CRLF hunk");
        let staged_no_eol = Command::new("git")
            .args(["show", ":no_eol.txt"])
            .current_dir(root)
            .output()
            .expect("git show no_eol")
            .stdout;
        assert_eq!(staged_no_eol, no_eol_edit.as_bytes());
        git_stage_hunk_blocking(root, &diff_no_eol.hunks[0].raw_patch, true, true)
            .expect("unstage no_eol CRLF hunk");
        git_stage_hunk_blocking(root, &diff_no_eol.hunks[0].raw_patch, true, false)
            .expect("discard no_eol CRLF hunk");
        assert_eq!(
            fs::read(root.join("no_eol.txt")).expect("read restored no_eol"),
            no_eol_orig.as_bytes()
        );
    }

    #[test]
    fn git_hunk_parser_and_apply_preserve_deleted_double_dash_and_added_double_plus_lines() {
        if Command::new("git").arg("--version").status().is_err() {
            return;
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.name", "Test"][..],
            &["config", "user.email", "t@example.com"][..],
            &["config", "commit.gpgsign", "false"][..],
            &["config", "core.autocrlf", "false"][..],
            &["config", "apply.whitespace", "error"][..],
        ] {
            let out = run_cmd("git", Some(root), args, None, MAX_GIT_TIMEOUT).expect("git setup");
            assert_eq!(out.exit_code, 0, "git {args:?}: {}", out.stderr);
        }

        let original = "SELECT 1;\n-- komentarz żółć\nSELECT 2;\n";
        let edited = "SELECT 1;\n++ licznik\nSELECT 2;\n";
        fs::write(root.join("query.sql"), original).expect("write original sql");
        let _ = run_cmd(
            "git",
            Some(root),
            &["add", "--", "query.sql"],
            None,
            MAX_GIT_TIMEOUT,
        );
        let commit_out = run_cmd(
            "git",
            Some(root),
            &["commit", "-m", "init sql"],
            None,
            MAX_GIT_TIMEOUT,
        )
        .expect("commit");
        assert_eq!(commit_out.exit_code, 0, "{}", commit_out.stderr);

        fs::write(root.join("query.sql"), edited).expect("write edited sql");

        let diff = git_diff_base_blocking(root, "query.sql", None, false).expect("diff sql");
        assert_eq!(diff.hunks.len(), 1);
        assert_eq!(diff.removed_lines, 1);
        assert_eq!(diff.added_lines, 1);
        assert!(
            diff.hunks[0]
                .lines
                .iter()
                .any(|l| l.kind == "del" && l.text == "-- komentarz żółć"),
            "deleted '-- komentarz żółć' line must not be dropped as a file header: {:?}",
            diff.hunks[0].lines
        );
        assert!(
            diff.hunks[0]
                .lines
                .iter()
                .any(|l| l.kind == "add" && l.text == "++ licznik"),
            "added '++ licznik' line must not be dropped as a file header: {:?}",
            diff.hunks[0].lines
        );

        // Stage the hunk and verify exact staged contents.
        let staged = git_stage_hunk_blocking(root, &diff.hunks[0].raw_patch, false, true)
            .expect("stage sql hunk");
        assert!(staged.staged.iter().any(|f| f.path == "query.sql"));
        let index_text = String::from_utf8(
            Command::new("git")
                .args(["show", ":query.sql"])
                .current_dir(root)
                .output()
                .expect("git show index")
                .stdout,
        )
        .expect("utf8");
        assert_eq!(index_text, edited);

        // Unstage and then discard the hunk cleanly.
        git_stage_hunk_blocking(root, &diff.hunks[0].raw_patch, true, true)
            .expect("unstage sql hunk");
        let discarded = git_stage_hunk_blocking(root, &diff.hunks[0].raw_patch, true, false)
            .expect("discard sql hunk");
        assert!(discarded.unstaged.is_empty());
        assert_eq!(
            fs::read_to_string(root.join("query.sql")).expect("read restored sql"),
            original
        );
    }

    #[cfg(unix)]
    #[test]
    fn run_cmd_does_not_deadlock_on_large_output_over_64k() {
        let out = run_cmd(
            "/bin/sh",
            None,
            &[
                "-c",
                "head -c 131072 /dev/zero | tr '\\0' 'A'; head -c 131072 /dev/zero | tr '\\0' 'E' >&2",
            ],
            None,
            Duration::from_secs(5),
        )
        .expect("run_cmd large output");
        assert_eq!(out.exit_code, 0);
        assert_eq!(out.stdout.len(), 131_072);
        assert_eq!(out.stderr.len(), 131_072);
    }

    #[test]
    fn repo_search_supports_real_regex_and_unicode_case_folding_without_panic() {
        let dir = tempfile::tempdir().expect("tempdir");
        // U+0130 ('İ') lowercases to 'i' + U+0307 (3 bytes vs 2 bytes), which used to panic when
        // slicing original `line` with byte offsets from `line.to_lowercase()`.
        fs::write(
            dir.path().join("unicode.txt"),
            "İstanbul prefix TargetWord suffix\nfoobar foo barfoo\n",
        )
        .expect("write unicode file");

        let ci = repo_search_blocking(dir.path(), "targetword", false, false, 50)
            .expect("case-insensitive unicode search must not panic");
        assert_eq!(ci.total_matches, 1);
        assert_eq!(ci.matches[0].line, 1);
        assert_eq!(ci.matches[0].length, "TargetWord".len());

        // Real regex whole-word `\bfoo\b` must match only the standalone `foo`, not `foobar`.
        let whole_word =
            repo_search_blocking(dir.path(), r"\bfoo\b", true, true, 50).expect("whole word regex");
        assert_eq!(whole_word.total_matches, 1);
        assert_eq!(whole_word.matches[0].line, 2);
        assert_eq!(whole_word.matches[0].column, 8);
        assert_eq!(whole_word.matches[0].length, 3);

        // Invalid regex returns a clean error.
        assert!(repo_search_blocking(dir.path(), "[unclosed", false, true, 50).is_err());
    }

    #[test]
    fn repo_search_reports_exact_utf16_columns_for_turkish_i_emoji_and_long_lines() {
        fn utf16_slice(s: &str, col_1based: usize, len: usize) -> String {
            let units: Vec<u16> = s.encode_utf16().collect();
            let start = col_1based.saturating_sub(1);
            String::from_utf16(&units[start..start + len]).expect("valid utf-16 slice")
        }

        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join("turkish.txt"),
            "Miasto: İstanbul (znak İ).\n",
        )
        .expect("write turkish");
        fs::write(dir.path().join("emoji.txt"), "🚀 zażółć gęślą jaźń\n").expect("write emoji");
        let long_line = format!("{}🚀 NeedleWord trailing context\n", "x".repeat(260));
        fs::write(dir.path().join("long.txt"), &long_line).expect("write long");

        // Turkish `İ` (U+0130) case-insensitive search: column 9, length 1 -> highlights "İ", not "s".
        let tr = repo_search_blocking(dir.path(), "İ", false, false, 50).expect("search İ");
        assert_eq!(tr.total_matches, 1);
        let m_tr = &tr.matches[0];
        assert_eq!(m_tr.path, "turkish.txt");
        assert_eq!(m_tr.column, 9);
        assert_eq!(m_tr.length, 1);
        assert_eq!(utf16_slice(&m_tr.text, m_tr.column, m_tr.length), "İ");

        // Non-BMP emoji before match: "🚀" is 2 UTF-16 code units + " " is 1 -> column 4, length 6.
        let em = repo_search_blocking(dir.path(), "zażółć", false, false, 50)
            .expect("search after emoji");
        assert_eq!(em.total_matches, 1);
        let m_em = &em.matches[0];
        assert_eq!(m_em.path, "emoji.txt");
        assert_eq!(m_em.column, 4);
        assert_eq!(m_em.length, 6);
        assert_eq!(utf16_slice(&m_em.text, m_em.column, m_em.length), "zażółć");

        // Searching the non-BMP emoji itself reports length 2 (surrogate pair).
        let rocket = repo_search_blocking(dir.path(), "🚀", true, false, 50).expect("search emoji");
        let m_rocket = rocket
            .matches
            .iter()
            .find(|m| m.path == "emoji.txt")
            .expect("emoji.txt match");
        assert_eq!(m_rocket.column, 1);
        assert_eq!(m_rocket.length, 2);
        assert_eq!(
            utf16_slice(&m_rocket.text, m_rocket.column, m_rocket.length),
            "🚀"
        );

        // Long line where match occurs past char 240: snippet windows around match with matching UTF-16 column/length.
        let long_res = repo_search_blocking(dir.path(), "needleword", false, false, 50)
            .expect("search long line");
        assert_eq!(long_res.total_matches, 1);
        let m_long = &long_res.matches[0];
        assert_eq!(m_long.path, "long.txt");
        assert!(m_long.text.starts_with('…'));
        assert!(m_long.text.chars().count() <= 240);
        assert_eq!(
            utf16_slice(&m_long.text, m_long.column, m_long.length),
            "NeedleWord"
        );
    }

    #[test]
    fn git_security_validation_and_threads_filter_and_clone_flag() {
        let dir = tempfile::tempdir().expect("tempdir");

        // Worktree rejects leading '-' paths.
        assert!(validate_worktree_path("--force").is_err());
        assert!(
            git_worktrees_blocking(
                dir.path(),
                "add",
                Some("--evil"),
                Some("main"),
                false,
                false
            )
            .is_err()
        );
        assert!(
            git_worktrees_blocking(dir.path(), "remove", Some("--evil"), None, false, false)
                .is_err()
        );

        // gh repo name rejects leading '-' and path traversal.
        assert!(validate_gh_repo_name("--public").is_err());
        assert!(validate_gh_repo_name("../bad").is_err());
        assert!(validate_gh_repo_name("owner/good-repo_1").is_ok());

        // Open in IDE rejects symlink escaping project root and detects Antigravity option.
        let ides = detect_available_ides();
        assert!(
            ides.iter()
                .any(|i| i.id == "antigravity" && i.label == "Antigravity")
        );
        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().expect("outside");
            let secret = outside.path().join("secret.txt");
            fs::write(&secret, "secret").unwrap();
            let link = dir.path().join("escape.txt");
            if std::os::unix::fs::symlink(&secret, &link).is_ok() {
                let err = resolve_ide_target_path(dir.path(), Some("escape.txt")).unwrap_err();
                assert!(err.starts_with("EACCES:"), "unexpected error: {err}");
            }
        }

        // Threads list excludes threads missing `project:` frontmatter when filtering by project.
        let chats = dir.path().join(".brulion").join("chats");
        fs::create_dir_all(&chats).unwrap();
        fs::write(
            chats.join("with_proj.md"),
            "---\ntitle: With Proj\nproject: alpha\n---\n\nBody\n",
        )
        .unwrap();
        fs::write(
            chats.join("no_proj.md"),
            "---\ntitle: No Proj\n---\n\nBody\n",
        )
        .unwrap();
        let filtered = code_threads_list_blocking(dir.path(), Some("alpha")).unwrap();
        assert_eq!(filtered.threads.len(), 1);
        assert_eq!(filtered.threads[0].title, "With Proj");

        // Invalid custom snooze date returns an error instead of silently waking.
        let bad_snooze = code_threads_action_blocking(
            dir.path(),
            ".brulion/chats/with_proj.md",
            "snooze",
            None,
            Some("not-a-real-date"),
            None,
        );
        assert!(
            bad_snooze.is_err(),
            "invalid custom snooze time must return Err"
        );

        // Clone with add_project = false must NOT register the project in CodeModeState.
        if Command::new("git").arg("--version").status().is_ok() {
            let src = tempfile::tempdir().unwrap();
            let _ = run_cmd(
                "git",
                Some(src.path()),
                &["init", "-b", "main"],
                None,
                MAX_GIT_TIMEOUT,
            );
            let _ = run_cmd(
                "git",
                Some(src.path()),
                &["config", "user.name", "T"],
                None,
                MAX_GIT_TIMEOUT,
            );
            let _ = run_cmd(
                "git",
                Some(src.path()),
                &["config", "user.email", "t@e"],
                None,
                MAX_GIT_TIMEOUT,
            );
            fs::write(src.path().join("README.md"), "hi\n").unwrap();
            let _ = run_cmd(
                "git",
                Some(src.path()),
                &["add", "."],
                None,
                MAX_GIT_TIMEOUT,
            );
            let _ = run_cmd(
                "git",
                Some(src.path()),
                &["commit", "-m", "init"],
                None,
                MAX_GIT_TIMEOUT,
            );

            let dst_parent = tempfile::tempdir().unwrap();
            let dst = dst_parent.path().join("cloned");
            let mut state = crate::code_mode::CodeModeState::with_state_path(None);
            let url = format!("file://{}", src.path().display());
            let dto = clone_and_optionally_register(
                &mut state,
                &url,
                &dst.to_string_lossy(),
                Some("Cloned"),
                false,
            )
            .expect("clone without adding project");
            assert_eq!(dto.name, "Cloned");
            assert!(state.projects_snapshot().is_empty());
        }
    }

    const HOSTILE_OPEN_TARGETS: &[&str] = &[
        r"C:\proj\src\x&calc",
        r"C:\proj\a|b",
        r"C:\proj\%PATH%",
        r"C:\proj\zażółć&echo",
        r"C:\proj\dir^x",
        r"C:\proj\Notatki\Zażółć gęślą jaźń.md",
        "x&calc",
        "a|b",
        "%PATH%",
        "zażółć&echo",
        "dir^x",
        "Notatki/Zażółć gęślą jaźń.md",
    ];

    #[test]
    fn system_open_on_windows_never_goes_through_cmd() {
        for target in HOSTILE_OPEN_TARGETS {
            let plan = system_open_plan(HostOs::Windows, target);
            if let SystemOpenPlan::Spawn { program, args } = &plan {
                let lower = program.to_ascii_lowercase();
                assert!(
                    lower != "cmd" && lower != "cmd.exe",
                    "Windows system-default open of {target:?} runs {program} {args:?}"
                );
            }
            assert_eq!(
                plan,
                SystemOpenPlan::ShellExecute {
                    path: (*target).to_owned()
                },
                "Windows must hand {target:?} unchanged to ShellExecute"
            );
        }
    }

    #[test]
    fn system_open_on_unix_passes_hostile_names_as_one_argument() {
        for target in HOSTILE_OPEN_TARGETS {
            assert_eq!(
                system_open_plan(HostOs::MacOs, target),
                SystemOpenPlan::Spawn {
                    program: "open",
                    args: vec![(*target).to_owned()],
                }
            );
            assert_eq!(
                system_open_plan(HostOs::OtherUnix, target),
                SystemOpenPlan::Spawn {
                    program: "xdg-open",
                    args: vec![(*target).to_owned()],
                }
            );
        }
    }

    #[test]
    fn host_os_current_matches_the_build_target() {
        let expected = if cfg!(target_os = "windows") {
            HostOs::Windows
        } else if cfg!(target_os = "macos") {
            HostOs::MacOs
        } else {
            HostOs::OtherUnix
        };
        assert_eq!(HostOs::current(), expected);
    }
}
