#!/usr/bin/env python3
"""The Rust workspace rules a compiler does not check (docs/RUST.md):

  R11  every core/app crate (rust/crates/brulion-*, not a platform crate) forbids unsafe code
       in its lib.rs, and takes the workspace's lints.
  R13  every active Cargo workspace (rust/, src-tauri/, src-wasm/, plugins/) is checked in CI
       with `cargo deny` (advisories, licenses, bans, sources) against the shared rust/deny.toml,
       and edits to rust/deny.toml trigger those workflows.
  Deps every crate in rust/crates/brulion-*/Cargo.toml inherits all external dependencies from
       rust/Cargo.toml [workspace.dependencies] (`<dep>.workspace = true`); only in-workspace
       sibling `brulion-*` path dependencies may use `path = ...`.
  Qt   dependencies on Qt-era core shims (`brulion-qt`, `brulion-qtjson`, `brulion-qurl`,
       `brulion-qxml`, `brulion-qsettings`) across rust/crates/brulion-*/Cargo.toml,
       src-tauri/Cargo.toml, and src-wasm/Cargo.toml match a monotonic per-shim allowlist:
       adding a new dependent fails, and removing one requires shrinking the allowlist.

Usage: scripts/rust-bridge-check.py [<repository root>]   (exit 1 and a line per problem)
"""
from __future__ import annotations

import os
import pathlib
import posixpath
import re
import shlex
import sys
import tomllib

# Active Cargo workspaces and the CI workflow responsible for checking each with cargo-deny.
# Archived `rust/atrament` (docs/DECISIONS.md, 2026-12-07) is intentionally excluded.
CARGO_DENY_WORKSPACES: tuple[tuple[str, str], ...] = (
    ("rust", ".github/workflows/rust.yml"),
    ("src-tauri", ".github/workflows/tauri.yml"),
    ("src-wasm", ".github/workflows/wasm-shell.yml"),
    ("plugins", ".github/workflows/plugins.yml"),
)
ARCHIVED_WORKSPACES: frozenset[str] = frozenset({"rust/atrament"})
REQUIRED_DENY_CHECKS: tuple[str, ...] = ("advisories", "licenses", "bans", "sources")
DENY_CONFIG_PATH = "rust/deny.toml"

_PRUNE_DIRS: frozenset[str] = frozenset(
    {".git", "target", "node_modules", "dist", "dist-wasm-web", "dist-fdroid", ".venv"}
)
_GLOBAL_VALUE_FLAGS: frozenset[str] = frozenset(
    {
        "-L",
        "--log-level",
        "-f",
        "--format",
        "-c",
        "--color",
        "--manifest-path",
        "--metadata-path",
        "--config",
        "--exclude",
        "-t",
        "--target",
        "--features",
    }
)
_CHECK_VALUE_FLAGS: frozenset[str] = frozenset(
    {"-g", "--graph", "-W", "--warn", "-A", "--allow", "-D", "--deny", "--feature-depth"}
)
_ENV_ASSIGN_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*=.*$")


def _strip_yaml_comment(line: str) -> str:
    """Remove an unquoted `# ...` comment from a single YAML line."""
    in_single = False
    in_double = False
    escaped = False
    for idx, ch in enumerate(line):
        if escaped:
            escaped = False
            continue
        if in_double and ch == "\\":
            escaped = True
            continue
        if ch == "'" and not in_double:
            in_single = not in_single
        elif ch == '"' and not in_single:
            in_double = not in_double
        elif ch == "#" and not in_single and not in_double:
            if idx == 0 or line[idx - 1].isspace():
                return line[:idx]
    return line


def _unquote_yaml_scalar(value: str) -> str:
    value = _strip_yaml_comment(value).strip()
    if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
        return value[1:-1]
    return value


def _extract_trigger_paths(text: str) -> dict[str, list[str]]:
    """Extract `on.<event>.paths` lists from a GitHub Actions workflow without PyYAML."""
    lines = text.splitlines()
    triggers: dict[str, list[str]] = {}

    on_idx = None
    for idx, raw in enumerate(lines):
        if not raw.startswith(" ") and re.match(r"^on\s*:", raw):
            on_idx = idx
            break
    if on_idx is None:
        return triggers

    idx = on_idx + 1
    current_event: str | None = None
    event_indent: int | None = None
    in_paths = False
    paths_indent = 0

    while idx < len(lines):
        raw = lines[idx]
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            idx += 1
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        if indent == 0:
            break

        if in_paths:
            if indent <= paths_indent:
                in_paths = False
            elif stripped.startswith("-"):
                item = _unquote_yaml_scalar(stripped[1:])
                if current_event is not None and item:
                    triggers.setdefault(current_event, []).append(item)
                idx += 1
                continue

        if event_indent is None or indent <= event_indent:
            m = re.match(r"^([A-Za-z0-9_-]+)\s*:", stripped)
            if m:
                event_indent = indent
                current_event = m.group(1)
                in_paths = False
            idx += 1
            continue

        if current_event is not None and re.match(r"^paths\s*:", stripped):
            rest = _strip_yaml_comment(stripped.split(":", 1)[1]).strip()
            triggers.setdefault(current_event, [])
            if rest.startswith("[") and rest.endswith("]"):
                for part in rest[1:-1].split(","):
                    item = _unquote_yaml_scalar(part)
                    if item:
                        triggers[current_event].append(item)
            else:
                in_paths = True
                paths_indent = indent
        idx += 1

    return triggers


def _extract_job_steps(text: str) -> dict[str, list[dict[str, object]]]:
    """Extract jobs and their steps (`working_dir`, `run`, `uses`) from a GitHub Actions workflow."""
    lines = text.splitlines()
    jobs: dict[str, list[dict[str, object]]] = {}

    jobs_idx = None
    for idx, raw in enumerate(lines):
        if not raw.startswith(" ") and re.match(r"^jobs\s*:", raw):
            jobs_idx = idx
            break
    if jobs_idx is None:
        return jobs

    idx = jobs_idx + 1
    job_indent: int | None = None
    current_job: str | None = None
    job_default_wd: str | None = None
    in_defaults = False
    defaults_indent = 0
    in_defaults_run = False
    defaults_run_indent = 0
    in_steps = False
    steps_indent = 0
    step_item_indent: int | None = None
    current_step: dict[str, object] | None = None

    def flush_step() -> None:
        nonlocal current_step
        if current_job is not None and current_step is not None:
            if current_step["working_dir"] is None:
                current_step["working_dir"] = job_default_wd
            jobs.setdefault(current_job, []).append(current_step)
            current_step = None

    while idx < len(lines):
        raw = lines[idx]
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            idx += 1
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        if indent == 0:
            break

        if job_indent is None or indent <= job_indent:
            flush_step()
            m = re.match(r"^([A-Za-z0-9_-]+)\s*:", stripped)
            if m:
                job_indent = indent
                current_job = m.group(1)
                jobs.setdefault(current_job, [])
                job_default_wd = None
                in_defaults = False
                in_defaults_run = False
                in_steps = False
                step_item_indent = None
            idx += 1
            continue

        if current_job is None:
            idx += 1
            continue

        if in_defaults and indent <= defaults_indent:
            in_defaults = False
            in_defaults_run = False
        if in_defaults_run and indent <= defaults_run_indent:
            in_defaults_run = False
        if in_steps and indent <= steps_indent:
            flush_step()
            in_steps = False
            step_item_indent = None

        if not in_steps:
            if re.match(r"^defaults\s*:", stripped):
                in_defaults = True
                defaults_indent = indent
            elif in_defaults and re.match(r"^run\s*:", stripped):
                in_defaults_run = True
                defaults_run_indent = indent
            elif in_defaults_run and re.match(r"^working-directory\s*:", stripped):
                job_default_wd = _unquote_yaml_scalar(stripped.split(":", 1)[1])
            elif re.match(r"^steps\s*:", stripped):
                in_steps = True
                steps_indent = indent
                step_item_indent = None
            idx += 1
            continue

        # Inside `steps:`.
        key_text = stripped
        key_indent = indent
        if stripped.startswith("- ") or stripped == "-":
            if step_item_indent is None or indent <= step_item_indent:
                flush_step()
                step_item_indent = indent
                current_step = {"working_dir": None, "run": "", "uses": ""}
                after_dash = stripped[1:].lstrip(" ")
                key_indent = indent + (len(stripped) - len(after_dash))
                key_text = after_dash

        if current_step is None:
            idx += 1
            continue

        if re.match(r"^working-directory\s*:", key_text):
            current_step["working_dir"] = _unquote_yaml_scalar(key_text.split(":", 1)[1])
            idx += 1
            continue

        if re.match(r"^uses\s*:", key_text):
            current_step["uses"] = _unquote_yaml_scalar(key_text.split(":", 1)[1])
            idx += 1
            continue

        if re.match(r"^run\s*:", key_text):
            rest = _strip_yaml_comment(key_text.split(":", 1)[1]).strip()
            if rest and rest[0] in ("|", ">"):
                block_lines: list[str] = []
                block_indent: int | None = None
                idx += 1
                while idx < len(lines):
                    braw = lines[idx]
                    bstripped = braw.strip()
                    if not bstripped:
                        block_lines.append("")
                        idx += 1
                        continue
                    bindent = len(braw) - len(braw.lstrip(" "))
                    if bindent <= key_indent:
                        break
                    if block_indent is None:
                        block_indent = bindent
                    block_lines.append(braw[min(bindent, block_indent) :])
                    idx += 1
                if rest[0] == ">":
                    current_step["run"] = " ".join(line.strip() for line in block_lines if line.strip())
                else:
                    current_step["run"] = "\n".join(block_lines)
                continue
            current_step["run"] = _unquote_yaml_scalar(rest)
            idx += 1
            continue

        idx += 1

    flush_step()
    return jobs


def _split_shell_commands(script: str) -> list[list[str]]:
    """Split a shell script into individual command token lists, ignoring comments."""
    # Join backslash-newline continuations first.
    logical_lines: list[str] = []
    buf = ""
    for raw_line in script.splitlines():
        if buf:
            buf += raw_line.lstrip()
        else:
            buf = raw_line
        if buf.endswith("\\") and not buf.endswith("\\\\"):
            buf = buf[:-1]
            continue
        logical_lines.append(buf)
        buf = ""
    if buf:
        logical_lines.append(buf)

    commands: list[list[str]] = []
    for line in logical_lines:
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        lexer = shlex.shlex(stripped, posix=True, punctuation_chars=";&|")
        lexer.whitespace_split = True
        # In POSIX shell, `#` only starts a comment at the beginning of a word, not mid-word
        # (e.g. `nixpkgs#cargo-deny`).
        lexer.commenters = ""
        try:
            tokens = list(lexer)
        except ValueError:
            continue
        cur: list[str] = []
        for tok in tokens:
            if tok.startswith("#"):
                break
            if tok in (";", "&&", "||", "|", "&"):
                if cur:
                    commands.append(cur)
                    cur = []
            else:
                cur.append(tok)
        if cur:
            commands.append(cur)
    return commands


def _parse_cargo_deny_invocation(tokens: list[str], working_dir: str | None) -> dict[str, object] | None:
    """Parse a `cargo deny ... check ...` command, or return None if not a cargo-deny check."""
    idx = 0
    while idx < len(tokens) and _ENV_ASSIGN_RE.match(tokens[idx]):
        idx += 1
    if idx + 1 >= len(tokens) or tokens[idx] != "cargo" or tokens[idx + 1] != "deny":
        return None
    idx += 2

    manifest_path: str | None = None
    config_path: str | None = None
    has_workspace_flag = False
    subcommand: str | None = None

    while idx < len(tokens):
        tok = tokens[idx]
        if tok == "--workspace":
            has_workspace_flag = True
            idx += 1
            continue
        if tok.startswith("--manifest-path="):
            manifest_path = tok.split("=", 1)[1]
            idx += 1
            continue
        if tok.startswith("--config="):
            config_path = tok.split("=", 1)[1]
            idx += 1
            continue
        if tok in _GLOBAL_VALUE_FLAGS:
            val = tokens[idx + 1] if idx + 1 < len(tokens) else ""
            if tok == "--manifest-path":
                manifest_path = val
            elif tok == "--config":
                config_path = val
            idx += 2
            continue
        if tok.startswith("-"):
            idx += 1
            continue
        subcommand = tok
        idx += 1
        break

    if subcommand != "check":
        return None

    checks: set[str] = set()
    while idx < len(tokens):
        tok = tokens[idx]
        if tok in _CHECK_VALUE_FLAGS:
            idx += 2
            continue
        if tok.startswith("-"):
            idx += 1
            continue
        checks.add(tok)
        idx += 1

    base = working_dir if working_dir not in (None, "", ".") else "."
    if manifest_path is not None:
        resolved_manifest = posixpath.normpath(posixpath.join(base, manifest_path))
        workspace_dir = posixpath.dirname(resolved_manifest)
    else:
        workspace_dir = posixpath.normpath(base)
        resolved_manifest = posixpath.normpath(posixpath.join(workspace_dir, "Cargo.toml"))

    if config_path is not None:
        resolved_config = posixpath.normpath(posixpath.join(base, config_path))
    else:
        resolved_config = posixpath.normpath(posixpath.join(base, "deny.toml"))

    return {
        "workspace_dir": workspace_dir,
        "manifest_path": resolved_manifest,
        "config_path": resolved_config,
        "has_workspace_flag": has_workspace_flag,
        "checks": checks,
    }


def _path_triggers_deny_toml(paths: list[str]) -> bool:
    for pattern in paths:
        norm = pattern.lstrip("./")
        if norm in (DENY_CONFIG_PATH, "rust/**", "rust/*", "**"):
            return True
    return False


def _discover_active_workspaces(root: pathlib.Path) -> set[str]:
    """Find all directories containing a Cargo.toml with a `[workspace]` table."""
    found: set[str] = set()
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = sorted(d for d in dirnames if d not in _PRUNE_DIRS)
        if "Cargo.toml" not in filenames:
            continue
        manifest = pathlib.Path(dirpath) / "Cargo.toml"
        rel_dir = manifest.parent.relative_to(root).as_posix()
        if rel_dir in ARCHIVED_WORKSPACES:
            continue
        try:
            data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError):
            continue
        if "workspace" in data:
            found.add(rel_dir)
    return found


def _workspace_needs_workspace_flag(manifest_path: pathlib.Path) -> bool:
    """Non-virtual workspaces with additional members need `--workspace` for cargo-deny."""
    try:
        data = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError):
        return False
    workspace = data.get("workspace")
    if not isinstance(workspace, dict):
        return False
    return "package" in data and bool(workspace.get("members"))


def check_deny_config(root: pathlib.Path) -> list[str]:
    problems: list[str] = []
    deny_toml = root / DENY_CONFIG_PATH
    if not deny_toml.is_file():
        return [f"{DENY_CONFIG_PATH}: missing shared cargo-deny configuration (R13)"]
    try:
        cfg = tomllib.loads(deny_toml.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as exc:
        return [f"{DENY_CONFIG_PATH}: invalid TOML ({exc})"]

    advisories = cfg.get("advisories")
    if not isinstance(advisories, dict):
        problems.append(f"{DENY_CONFIG_PATH}: missing [advisories] section (R13)")
    elif advisories.get("yanked") != "deny":
        problems.append(f'{DENY_CONFIG_PATH}: [advisories].yanked must be "deny" (R13)')

    licenses = cfg.get("licenses")
    if not isinstance(licenses, dict) or not licenses.get("allow"):
        problems.append(f"{DENY_CONFIG_PATH}: [licenses].allow must be a non-empty allowlist (R13)")

    bans = cfg.get("bans")
    if not isinstance(bans, dict) or bans.get("wildcards") != "deny":
        problems.append(f'{DENY_CONFIG_PATH}: [bans].wildcards must be "deny" (R13)')

    sources = cfg.get("sources")
    if not isinstance(sources, dict):
        problems.append(f"{DENY_CONFIG_PATH}: missing [sources] section (R13)")
    else:
        if sources.get("unknown-registry") != "deny":
            problems.append(f'{DENY_CONFIG_PATH}: [sources].unknown-registry must be "deny" (R13)')
        if sources.get("unknown-git") != "deny":
            problems.append(f'{DENY_CONFIG_PATH}: [sources].unknown-git must be "deny" (R13)')

    return problems


def check_cargo_deny_coverage(root: pathlib.Path) -> list[str]:
    problems = check_deny_config(root)

    expected_workspaces = {ws for ws, _ in CARGO_DENY_WORKSPACES}
    discovered = _discover_active_workspaces(root)
    for extra in sorted(discovered - expected_workspaces):
        problems.append(
            f"{extra}/Cargo.toml: active Cargo workspace is not registered for CI cargo-deny checks "
            f"in scripts/rust-bridge-check.py (R13)"
        )

    for ws, wf_rel in CARGO_DENY_WORKSPACES:
        manifest = root / ws / "Cargo.toml"
        if not manifest.is_file():
            problems.append(f"{ws}/Cargo.toml: expected Cargo workspace manifest is missing (R13)")
            continue
        needs_ws_flag = _workspace_needs_workspace_flag(manifest)

        wf_path = root / wf_rel
        if not wf_path.is_file():
            problems.append(f"{wf_rel}: missing CI workflow for cargo-deny on {ws}/ (R13)")
            continue
        wf_text = wf_path.read_text(encoding="utf-8")

        triggers = _extract_trigger_paths(wf_text)
        for event in ("push", "pull_request"):
            if event in triggers and not _path_triggers_deny_toml(triggers[event]):
                problems.append(
                    f"{wf_rel}: on.{event}.paths does not include {DENY_CONFIG_PATH} "
                    f"(changes to shared cargo-deny policy would skip {ws}/)"
                )

        jobs = _extract_job_steps(wf_text)
        matching_invocations: list[tuple[str, dict[str, object]]] = []
        jobs_with_install: set[str] = set()

        for job_id, steps in jobs.items():
            for step in steps:
                run_text = str(step.get("run", ""))
                uses_text = str(step.get("uses", ""))
                wd = step.get("working_dir")
                wd_str = str(wd) if isinstance(wd, str) else None
                if "cargo-deny" in uses_text or any(
                    "cargo-deny" in " ".join(cmd) for cmd in _split_shell_commands(run_text)
                ):
                    jobs_with_install.add(job_id)
                for cmd in _split_shell_commands(run_text):
                    parsed = _parse_cargo_deny_invocation(cmd, wd_str)
                    if parsed is not None and parsed["workspace_dir"] == ws:
                        matching_invocations.append((job_id, parsed))

        if not matching_invocations:
            problems.append(
                f"{wf_rel}: missing `cargo deny check advisories licenses bans sources` for {ws}/ (R13)"
            )
            continue

        valid_found = False
        invocation_issues: list[str] = []
        for job_id, inv in matching_invocations:
            issues: list[str] = []
            if job_id not in jobs_with_install:
                issues.append(f"job `{job_id}` runs `cargo deny` without installing `cargo-deny`")
            if inv["config_path"] != DENY_CONFIG_PATH:
                issues.append(
                    f"uses config `{inv['config_path']}` instead of `{DENY_CONFIG_PATH}`"
                )
            checks = inv["checks"]
            assert isinstance(checks, set)
            if "all" not in checks:
                missing = [c for c in REQUIRED_DENY_CHECKS if c not in checks]
                if missing:
                    issues.append(f"omits cargo-deny check(s): {', '.join(missing)}")
            if needs_ws_flag and not inv["has_workspace_flag"]:
                issues.append(f"missing `--workspace` flag for multi-member workspace {ws}/")
            if not issues:
                valid_found = True
                break
            invocation_issues.extend(issues)

        if not valid_found:
            for issue in invocation_issues:
                problems.append(f"{wf_rel} ({ws}/): {issue} (R13)")

    return problems


def check_workspace_crates(root: pathlib.Path) -> list[str]:
    crates = root / "rust" / "crates"
    problems: list[str] = []
    for crate in sorted(crates.glob("brulion-*")):
        name = crate.name
        if name.startswith("brulion-platform"):
            continue
        lib = crate / "src" / "lib.rs"
        if lib.exists() and "#![forbid(unsafe_code)]" not in lib.read_text(encoding="utf-8"):
            problems.append(f"{lib.relative_to(root)}: no #![forbid(unsafe_code)] (R11: a core crate)")
        manifest = crate / "Cargo.toml"
        if manifest.exists() and not re.search(
            r"^\[lints\]\s*\nworkspace\s*=\s*true",
            manifest.read_text(encoding="utf-8"),
            re.M,
        ):
            problems.append(
                f"{manifest.relative_to(root)}: takes not the workspace's lints ([lints] workspace = true)"
            )
    return problems


_DEP_SECTIONS: tuple[str, ...] = ("dependencies", "dev-dependencies", "build-dependencies")
_FORBIDDEN_WITH_WORKSPACE: tuple[str, ...] = ("version", "path", "git", "registry")
_FORBIDDEN_WITH_PATH: tuple[str, ...] = ("version", "git", "registry")

QT_SHIM_NAMES: tuple[str, ...] = (
    "brulion-qt",
    "brulion-qtjson",
    "brulion-qurl",
    "brulion-qxml",
    "brulion-qsettings",
)
_QT_SHIM_SET: frozenset[str] = frozenset(QT_SHIM_NAMES)

# Monotonic per-shim reverse-dependency allowlist (repo-relative crate directories).
# Adding a new dependent fails CI; removing an existing dependent requires shrinking this list.
# Entries marked `# orphan` belong to the 16 unreachable crates slated for removal in TODO.md
# (`brulion-app-qr` has no Qt-shim deps). Entries marked `# unlinked` are `brulion-app-extensions`
# and `brulion-app-settings` (tracked separately in TODO.md). `brulion-qsettings` must stay
# restricted to its 4 legacy INI settings/migration carriers.
QT_SHIM_ALLOWLIST: dict[str, tuple[str, ...]] = {
    # brulion-qt: 87 total (70 active, 15 orphan, 2 unlinked)
    "brulion-qt": (
        "rust/crates/brulion-acp",
        "rust/crates/brulion-agentlimits",
        "rust/crates/brulion-agentusage",
        "rust/crates/brulion-ai",
        "rust/crates/brulion-aireport",
        "rust/crates/brulion-app-ai-devices",  # orphan
        "rust/crates/brulion-app-attachments",
        "rust/crates/brulion-app-background",  # orphan
        "rust/crates/brulion-app-calendars",  # orphan
        "rust/crates/brulion-app-canvas",  # orphan
        "rust/crates/brulion-app-chats",  # orphan
        "rust/crates/brulion-app-code",
        "rust/crates/brulion-app-content",  # orphan
        "rust/crates/brulion-app-diag",
        "rust/crates/brulion-app-drawing",  # orphan
        "rust/crates/brulion-app-editor",
        "rust/crates/brulion-app-entry",  # orphan
        "rust/crates/brulion-app-extensions",  # unlinked
        "rust/crates/brulion-app-extensionviews",  # orphan
        "rust/crates/brulion-app-io",
        "rust/crates/brulion-app-media",  # orphan
        "rust/crates/brulion-app-navigation",  # orphan
        "rust/crates/brulion-app-notify",
        "rust/crates/brulion-app-pdf",
        "rust/crates/brulion-app-planning",
        "rust/crates/brulion-app-projects",  # orphan
        "rust/crates/brulion-app-scan",
        "rust/crates/brulion-app-services",
        "rust/crates/brulion-app-settings",  # unlinked
        "rust/crates/brulion-app-shell",
        "rust/crates/brulion-app-sync",  # orphan
        "rust/crates/brulion-app-terminal",
        "rust/crates/brulion-app-ui",
        "rust/crates/brulion-app-widgets",
        "rust/crates/brulion-app-workspace",  # orphan
        "rust/crates/brulion-app-workspace-ops",  # orphan
        "rust/crates/brulion-attachments",
        "rust/crates/brulion-automation",
        "rust/crates/brulion-backup",
        "rust/crates/brulion-calc",
        "rust/crates/brulion-caldav",
        "rust/crates/brulion-canvas",
        "rust/crates/brulion-chart",
        "rust/crates/brulion-chat",
        "rust/crates/brulion-cli",
        "rust/crates/brulion-cli-serve",
        "rust/crates/brulion-clipper",
        "rust/crates/brulion-cloudimport",
        "rust/crates/brulion-codeai",
        "rust/crates/brulion-codefiles",
        "rust/crates/brulion-codethreads",
        "rust/crates/brulion-comments",
        "rust/crates/brulion-dataview",
        "rust/crates/brulion-diagram",
        "rust/crates/brulion-drawing",
        "rust/crates/brulion-extensions",
        "rust/crates/brulion-gitcli",
        "rust/crates/brulion-github",
        "rust/crates/brulion-index",
        "rust/crates/brulion-io",
        "rust/crates/brulion-ipc",
        "rust/crates/brulion-log",
        "rust/crates/brulion-markdown",
        "rust/crates/brulion-media",
        "rust/crates/brulion-mstodo",
        "rust/crates/brulion-notebook",
        "rust/crates/brulion-pdfoutline",
        "rust/crates/brulion-publish",
        "rust/crates/brulion-qr",
        "rust/crates/brulion-qsettings",  # shim-to-shim
        "rust/crates/brulion-qurl",  # shim-to-shim
        "rust/crates/brulion-qxml",  # shim-to-shim
        "rust/crates/brulion-reminders",
        "rust/crates/brulion-schedule",
        "rust/crates/brulion-secretdrop",
        "rust/crates/brulion-speech",
        "rust/crates/brulion-spell",
        "rust/crates/brulion-stats",
        "rust/crates/brulion-sync",
        "rust/crates/brulion-tailscale",
        "rust/crates/brulion-term",
        "rust/crates/brulion-vault",
        "rust/crates/brulion-views",
        "rust/crates/brulion-wasm-plugins",
        "rust/crates/brulion-webpicture",
        "rust/crates/brulion-writing",
        "src-tauri",  # package "brulion"
    ),
    # brulion-qtjson: 55 total (42 active, 11 orphan, 2 unlinked)
    "brulion-qtjson": (
        "rust/crates/brulion-acp",
        "rust/crates/brulion-agentlimits",
        "rust/crates/brulion-agentusage",
        "rust/crates/brulion-ai",
        "rust/crates/brulion-app-ai-devices",  # orphan
        "rust/crates/brulion-app-background",  # orphan
        "rust/crates/brulion-app-calendars",  # orphan
        "rust/crates/brulion-app-chats",  # orphan
        "rust/crates/brulion-app-diag",
        "rust/crates/brulion-app-drawing",  # orphan
        "rust/crates/brulion-app-entry",  # orphan
        "rust/crates/brulion-app-extensions",  # unlinked
        "rust/crates/brulion-app-navigation",  # orphan
        "rust/crates/brulion-app-notify",
        "rust/crates/brulion-app-pdf",
        "rust/crates/brulion-app-projects",  # orphan
        "rust/crates/brulion-app-services",
        "rust/crates/brulion-app-settings",  # unlinked
        "rust/crates/brulion-app-shell",
        "rust/crates/brulion-app-sync",  # orphan
        "rust/crates/brulion-app-terminal",
        "rust/crates/brulion-app-ui",
        "rust/crates/brulion-app-widgets",
        "rust/crates/brulion-app-workspace",  # orphan
        "rust/crates/brulion-app-workspace-ops",  # orphan
        "rust/crates/brulion-appupdate",
        "rust/crates/brulion-automation",
        "rust/crates/brulion-backup",
        "rust/crates/brulion-caldav",
        "rust/crates/brulion-canvas",
        "rust/crates/brulion-cli",
        "rust/crates/brulion-cli-serve",
        "rust/crates/brulion-clipper",
        "rust/crates/brulion-cloudimport",
        "rust/crates/brulion-codeai",
        "rust/crates/brulion-codefiles",
        "rust/crates/brulion-drawing",
        "rust/crates/brulion-encryption",
        "rust/crates/brulion-extensions",
        "rust/crates/brulion-gitcli",
        "rust/crates/brulion-github",
        "rust/crates/brulion-io",
        "rust/crates/brulion-ipc",
        "rust/crates/brulion-mstodo",
        "rust/crates/brulion-notebook",
        "rust/crates/brulion-publish",
        "rust/crates/brulion-qsettings",  # shim-to-shim
        "rust/crates/brulion-reminders",
        "rust/crates/brulion-semantic",
        "rust/crates/brulion-sync",
        "rust/crates/brulion-tailscale",
        "rust/crates/brulion-vault",
        "rust/crates/brulion-wasm-plugins",
        "rust/crates/brulion-webhook",
        "src-tauri",  # package "brulion"
    ),
    # brulion-qurl: 42 total (29 active incl. 2 dev-only, 12 orphan, 1 unlinked)
    "brulion-qurl": (
        "rust/crates/brulion-acp",
        "rust/crates/brulion-ai",
        "rust/crates/brulion-aireport",
        "rust/crates/brulion-app-ai-devices",  # orphan
        "rust/crates/brulion-app-background",  # orphan (dev-dependencies)
        "rust/crates/brulion-app-calendars",  # orphan
        "rust/crates/brulion-app-canvas",  # orphan
        "rust/crates/brulion-app-chats",  # orphan
        "rust/crates/brulion-app-diag",
        "rust/crates/brulion-app-editor",
        "rust/crates/brulion-app-entry",  # orphan
        "rust/crates/brulion-app-extensionviews",  # orphan
        "rust/crates/brulion-app-io",
        "rust/crates/brulion-app-media",  # orphan
        "rust/crates/brulion-app-notify",
        "rust/crates/brulion-app-pdf",
        "rust/crates/brulion-app-projects",  # orphan
        "rust/crates/brulion-app-scan",
        "rust/crates/brulion-app-services",
        "rust/crates/brulion-app-settings",  # unlinked
        "rust/crates/brulion-app-sync",  # orphan
        "rust/crates/brulion-app-terminal",
        "rust/crates/brulion-app-workspace",  # orphan
        "rust/crates/brulion-app-workspace-ops",  # orphan
        "rust/crates/brulion-caldav",
        "rust/crates/brulion-canvas",
        "rust/crates/brulion-cli",
        "rust/crates/brulion-cli-serve",
        "rust/crates/brulion-clipper",
        "rust/crates/brulion-cloudimport",
        "rust/crates/brulion-codefiles",
        "rust/crates/brulion-github",
        "rust/crates/brulion-io",
        "rust/crates/brulion-mstodo",
        "rust/crates/brulion-notebook",
        "rust/crates/brulion-publish",
        "rust/crates/brulion-semantic",  # dev-dependencies only
        "rust/crates/brulion-speech",  # dev-dependencies only
        "rust/crates/brulion-sync",
        "rust/crates/brulion-tailscale",
        "rust/crates/brulion-webpicture",
        "src-tauri",  # package "brulion"
    ),
    # brulion-qxml: 7 total (6 active, 1 orphan)
    "brulion-qxml": (
        "rust/crates/brulion-app-notify",
        "rust/crates/brulion-app-sync",  # orphan
        "rust/crates/brulion-attachments",
        "rust/crates/brulion-caldav",
        "rust/crates/brulion-drawing",
        "rust/crates/brulion-io",
        "rust/crates/brulion-sync",
    ),
    # brulion-qsettings: 4 total (4 active — legacy Qt INI settings/migration carriers only)
    "brulion-qsettings": (
        "rust/crates/brulion-cli",
        "rust/crates/brulion-cli-serve",
        "rust/crates/brulion-ipc",
        "src-tauri",  # package "brulion" (legacy_qt.rs)
    ),
}


def _iter_dependency_tables(data: dict[str, object]) -> list[tuple[str, dict[str, object]]]:
    """Return `(section_name, table)` pairs for all dependency tables in a parsed Cargo.toml."""
    tables: list[tuple[str, dict[str, object]]] = []
    for section in _DEP_SECTIONS:
        table = data.get(section)
        if isinstance(table, dict):
            tables.append((section, table))
    targets = data.get("target")
    if isinstance(targets, dict):
        for target_cfg, target_table in sorted(targets.items()):
            if not isinstance(target_table, dict):
                continue
            for section in _DEP_SECTIONS:
                table = target_table.get(section)
                if isinstance(table, dict):
                    tables.append((f"target.{target_cfg}.{section}", table))
    return tables


def _qt_shim_manifests(root: pathlib.Path) -> list[pathlib.Path]:
    """Collect Cargo manifests checked by the Qt-era shim dependency ratchet."""
    manifests = sorted((root / "rust" / "crates").glob("brulion-*/Cargo.toml"))
    for extra in ("src-tauri/Cargo.toml", "src-wasm/Cargo.toml"):
        manifest = root / extra
        if manifest.is_file():
            manifests.append(manifest)
    return manifests


def _extract_workspace_dependencies(data: dict[str, object]) -> dict[str, object]:
    """Return `[workspace.dependencies]` from a parsed workspace Cargo.toml, or `{}`."""
    ws_table = data.get("workspace")
    if not isinstance(ws_table, dict):
        return {}
    deps_table = ws_table.get("dependencies")
    return deps_table if isinstance(deps_table, dict) else {}


def _matched_qt_shims(
    dep_name: str,
    spec: object,
    manifest_dir: pathlib.Path,
    *,
    workspace_deps: dict[str, object] | None = None,
    workspace_dir: pathlib.Path | None = None,
) -> set[str]:
    """Return Qt shim crate names referenced by a single dependency entry."""
    matched: set[str] = set()
    pkg_name = (
        spec["package"]
        if isinstance(spec, dict) and isinstance(spec.get("package"), str)
        else dep_name
    )
    norm_pkg = pkg_name.replace("_", "-")
    if norm_pkg in _QT_SHIM_SET:
        matched.add(norm_pkg)
    if isinstance(spec, dict) and isinstance(spec.get("path"), str):
        path_name = (manifest_dir / spec["path"]).resolve().name.replace("_", "-")
        if path_name in _QT_SHIM_SET:
            matched.add(path_name)
    if (
        isinstance(spec, dict)
        and spec.get("workspace") is True
        and workspace_deps is not None
        and workspace_dir is not None
        and dep_name in workspace_deps
    ):
        # Single-hop resolution: follow Cargo's `[workspace.dependencies]` alias without recursing.
        matched.update(_matched_qt_shims(dep_name, workspace_deps[dep_name], workspace_dir))
    return matched


def check_qt_shim_ratchet(
    root: pathlib.Path,
    allowlist: dict[str, tuple[str, ...]] | None = None,
) -> list[str]:
    """Enforce a monotonic per-shim allowlist for `brulion-qt*` dependencies."""
    effective = QT_SHIM_ALLOWLIST if allowlist is None else allowlist
    problems: list[str] = []

    for extra_shim in sorted(set(effective) - _QT_SHIM_SET):
        problems.append(
            f"scripts/rust-bridge-check.py: unknown Qt shim key `{extra_shim}` in QT_SHIM_ALLOWLIST"
        )

    rust_ws_dir = root / "rust"
    rust_ws_manifest = rust_ws_dir / "Cargo.toml"
    rust_ws_deps: dict[str, object] = {}
    if rust_ws_manifest.is_file():
        try:
            rust_ws_data = tomllib.loads(rust_ws_manifest.read_text(encoding="utf-8"))
        except tomllib.TOMLDecodeError as exc:
            return [f"rust/Cargo.toml: invalid TOML ({exc})"]
        rust_ws_deps = _extract_workspace_dependencies(rust_ws_data)

    found: dict[str, dict[str, list[str]]] = {shim: {} for shim in QT_SHIM_NAMES}
    unreadable_dirs: set[str] = set()

    for manifest in _qt_shim_manifests(root):
        rel = manifest.relative_to(root).as_posix()
        rel_dir = manifest.parent.relative_to(root).as_posix()
        try:
            data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        except tomllib.TOMLDecodeError as exc:
            problems.append(f"{rel}: invalid TOML ({exc})")
            unreadable_dirs.add(rel_dir)
            continue

        if rel_dir.startswith("rust/crates/"):
            ws_deps = rust_ws_deps
            ws_dir = rust_ws_dir
        else:
            ws_deps = _extract_workspace_dependencies(data)
            ws_dir = manifest.parent

        for section, table in _iter_dependency_tables(data):
            for dep_name, spec in sorted(table.items()):
                for shim in _matched_qt_shims(
                    dep_name,
                    spec,
                    manifest.parent,
                    workspace_deps=ws_deps,
                    workspace_dir=ws_dir,
                ):
                    found[shim].setdefault(rel_dir, []).append(f"[{section}].{dep_name}")

    for shim in QT_SHIM_NAMES:
        allowed_entries = effective.get(shim, ())
        if list(allowed_entries) != sorted(set(allowed_entries)):
            problems.append(
                f"scripts/rust-bridge-check.py: QT_SHIM_ALLOWLIST[{shim!r}] must be sorted and duplicate-free"
            )
        allowed = set(allowed_entries)
        actual = found[shim]

        for crate_dir in sorted(set(actual) - allowed):
            refs = ", ".join(sorted(actual[crate_dir]))
            problems.append(
                f"{crate_dir}/Cargo.toml: un-allowlisted dependency on Qt shim `{shim}` ({refs}); "
                f"use standard Rust primitives instead of adding new `{shim}` dependents (Qt ratchet)"
            )
        for crate_dir in sorted(allowed - set(actual)):
            if crate_dir in unreadable_dirs:
                continue
            problems.append(
                f"scripts/rust-bridge-check.py: stale Qt shim ratchet entry `{crate_dir}` for `{shim}` "
                f"(no longer depends on `{shim}` or was removed; shrink QT_SHIM_ALLOWLIST)"
            )

    return problems


def check_workspace_dependencies(root: pathlib.Path) -> list[str]:
    """Ensure every external dependency in `rust/crates/brulion-*/Cargo.toml` uses `.workspace = true`."""
    problems: list[str] = []
    ws_manifest = root / "rust" / "Cargo.toml"
    workspace_deps: set[str] = set()
    if ws_manifest.is_file():
        try:
            ws_data = tomllib.loads(ws_manifest.read_text(encoding="utf-8"))
        except tomllib.TOMLDecodeError as exc:
            return [f"rust/Cargo.toml: invalid TOML ({exc})"]
        workspace_deps = set(_extract_workspace_dependencies(ws_data).keys())

    crates_dir = (root / "rust" / "crates").resolve()
    for crate in sorted((root / "rust" / "crates").glob("brulion-*")):
        manifest = crate / "Cargo.toml"
        if not manifest.is_file():
            continue
        rel = manifest.relative_to(root).as_posix()
        try:
            data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        except tomllib.TOMLDecodeError as exc:
            problems.append(f"{rel}: invalid TOML ({exc})")
            continue

        for section, table in _iter_dependency_tables(data):
            for dep_name, spec in sorted(table.items()):
                if isinstance(spec, dict) and spec.get("workspace") is True:
                    for forbidden in _FORBIDDEN_WITH_WORKSPACE:
                        if forbidden in spec:
                            problems.append(
                                f"{rel}: [{section}].{dep_name} combines `workspace = true` with `{forbidden}`"
                            )
                    if dep_name not in workspace_deps:
                        problems.append(
                            f"{rel}: [{section}].{dep_name} sets `workspace = true`, "
                            f"but `{dep_name}` is not declared in rust/Cargo.toml [workspace.dependencies]"
                        )
                    continue

                if isinstance(spec, dict) and isinstance(spec.get("path"), str):
                    for forbidden in _FORBIDDEN_WITH_PATH:
                        if forbidden in spec:
                            problems.append(
                                f"{rel}: [{section}].{dep_name} combines `path` with `{forbidden}`; "
                                f"external dependencies must inherit from [workspace.dependencies] "
                                f"({dep_name}.workspace = true)"
                            )
                    resolved = (manifest.parent / spec["path"]).resolve()
                    if not resolved.is_relative_to(crates_dir) or not resolved.name.startswith("brulion-"):
                        problems.append(
                            f"{rel}: [{section}].{dep_name} path `{spec['path']}` escapes "
                            f"rust/crates/brulion-*; external dependencies must inherit from "
                            f"[workspace.dependencies] ({dep_name}.workspace = true)"
                        )
                    continue

                problems.append(
                    f"{rel}: [{section}].{dep_name} specifies an external dependency directly "
                    f"instead of inheriting from [workspace.dependencies] ({dep_name}.workspace = true)"
                )

    return problems


def check_repo(
    root: pathlib.Path,
    *,
    qt_shim_allowlist: dict[str, tuple[str, ...]] | None = None,
) -> list[str]:
    return (
        check_workspace_crates(root)
        + check_workspace_dependencies(root)
        + check_qt_shim_ratchet(root, allowlist=qt_shim_allowlist)
        + check_cargo_deny_coverage(root)
    )


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    root = pathlib.Path(args[0] if args else pathlib.Path(__file__).resolve().parent.parent)
    problems = check_repo(root)
    for problem in problems:
        print(problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
