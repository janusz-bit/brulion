#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Verifies Brulion's agent skills, instruction symlinks, routing, and skill references:

  * .agents/skills/<name>/SKILL.md and packaging/agent/<name>/SKILL.md frontmatter and line count
  * .claude/skills/<name> relative symlinks to ../../.agents/skills/<name>
  * AGENTS.md and GEMINI.md relative symlinks to CLAUDE.md, and CLAUDE.md size (<= 30,000 bytes)
  * CLAUDE.md `## Skills` routing items match every skill directory and existing doc/rule paths
  * Every `brulion-cli app …` command and option named in skill Markdown exists in
    rust/crates/brulion-cli/src/registry/defs.rs
  * Every repository path, workflow file, artifact name, and `--object-name` testid named in
    skill Markdown exists in the tree

Also runs self-tests on broken and valid temporary fixture trees.
Zero external dependencies (Python 3 stdlib only).
Usage: python3 tests/scripts/tst_agent_skills.py [repository root]
"""

import os
import pathlib
import re
import shlex
import sys
import tempfile

ROOT = pathlib.Path(
    sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]
).resolve()

SKILLS_DIR = ".agents/skills"
LINKS_DIR = ".claude/skills"
SHIPPED_DIR = "packaging/agent"
INSTRUCTION_LINKS = ("AGENTS.md", "GEMINI.md")
INSTRUCTIONS_MAX_BYTES = 30_000
DESCRIPTION_MAX_CHARS = 1024
NAME_MAX_CHARS = 64
SKILL_MAX_LINES = 500
ROUTING_HEADING = "## Skills"
COMMAND_TABLE = "rust/crates/brulion-cli/src/registry/defs.rs"

# From rust/crates/brulion-cli/src/args.rs (value_field + flag_field).
GLOBAL_OPTIONS = {
    "--vault",
    "--state-dir",
    "--format",
    "--now",
    "--lang",
    "--profile",
    "--no-history",
    "--compact",
    "--dry-run",
    "--diff",
    "--read-only",
    "--allow-destructive",
    "--stdin",
    "--verbose",
    "--help",
}

BUILD_OUTPUTS = (
    "rust/target/",
    "src-tauri/target/",
    "src-wasm/target/",
    "web/dist",
    "web/node_modules/",
    "dist-",
)

NAME_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$", re.ASCII)
WHEN_CLAUSE_RE = re.compile(
    r"\bUse (?:it |this skill )?(?:when(?:ever)?|to|for|before|after|if)\b"
)
KEY_LINE_RE = re.compile(r"^([a-z][a-z0-9_-]*):(.*)$")
CMD_WORD_RE = re.compile(r"^[a-z][a-z0-9-]*$", re.ASCII)
OBJECT_NAME_RE = re.compile(r"^[a-z0-9][a-z0-9-]*$", re.ASCII)

failed = 0


def expect(what: str, ok: object, detail: str = "") -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        suffix = f" ({detail})" if detail else ""
        print(f"FAIL!  : {what}{suffix}")
        failed += 1


def option_name(arg_name: str) -> str:
    """Matches rust/crates/brulion-cli/src/registry/mod.rs:option_name."""
    out = ["--"]
    for ch in arg_name:
        if ch.isupper():
            out.append("-")
        out.append(ch.lower())
    return "".join(out)


def parse_frontmatter(text: str) -> tuple[dict[str, str], list[str]]:
    """Parses YAML frontmatter from a SKILL.md file."""
    errors: list[str] = []
    if not text:
        return {}, ["file is empty (missing opening --- frontmatter fence)"]
    if text.startswith("\ufeff"):
        return {}, ["UTF-8 BOM before opening --- frontmatter fence"]

    lines = text.splitlines()
    if not lines or lines[0].strip() != "---":
        return {}, ["missing opening --- frontmatter fence on line 1"]

    closing_idx = None
    for idx in range(1, len(lines)):
        if lines[idx].strip() == "---":
            closing_idx = idx
            break
    if closing_idx is None:
        return {}, ["missing closing --- frontmatter fence"]

    data: dict[str, str] = {}
    block = lines[1:closing_idx]
    i = 0
    while i < len(block):
        line = block[i]
        if not line.strip() or line.lstrip().startswith("#"):
            i += 1
            continue
        m = KEY_LINE_RE.match(line)
        if not m:
            errors.append(f"frontmatter line {i + 2}: unexpected line {line!r}")
            i += 1
            continue
        key = m.group(1)
        raw_val = m.group(2).strip()
        if key in data:
            errors.append(f"frontmatter duplicate key '{key}'")

        # Handle block scalars (> or |) and indented continuation lines.
        if raw_val in (">", "|", ">-", "|-"):
            style = raw_val[0]
            cont_lines: list[str] = []
            i += 1
            while i < len(block) and (block[i].startswith((" ", "\t")) or not block[i].strip()):
                cont_lines.append(block[i].strip())
                i += 1
            if style == "|":
                val = "\n".join(cont_lines).strip()
            else:
                val = " ".join(part for part in cont_lines if part)
        else:
            parts = [raw_val] if raw_val else []
            i += 1
            while i < len(block) and block[i].startswith((" ", "\t")):
                stripped = block[i].strip()
                if stripped:
                    parts.append(stripped)
                i += 1
            val = " ".join(parts)
            if len(val) >= 2 and val[0] == val[-1] and val[0] in ("'", '"'):
                val = val[1:-1]
            elif re.search(r":(\s|$)|\s#", val):
                # YAML ends a plain value there: a strict parser refuses the file or cuts the text.
                errors.append(f"frontmatter '{key}': a value with ': ' or ' #' needs quotes")

        data[key] = val

    return data, errors


def check_skill_file(path: pathlib.Path) -> list[str]:
    """Validates a SKILL.md file's frontmatter, name, description, and line count."""
    errors: list[str] = []
    if not path.is_file():
        return [f"{path}: file does not exist"]

    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()
    if len(lines) > SKILL_MAX_LINES:
        errors.append(f"{path}: {len(lines)} lines exceeds limit of {SKILL_MAX_LINES}")

    fm, fm_errors = parse_frontmatter(text)
    errors.extend(f"{path}: {e}" for e in fm_errors)
    if fm_errors:
        return errors

    dir_name = path.parent.name
    name = fm.get("name", "")
    if not name:
        errors.append(f"{path}: missing frontmatter 'name'")
    else:
        if name != dir_name:
            errors.append(f"{path}: frontmatter name '{name}' != directory name '{dir_name}'")
        if len(name) > NAME_MAX_CHARS:
            errors.append(f"{path}: name '{name}' exceeds {NAME_MAX_CHARS} characters")
        if not NAME_RE.match(name):
            errors.append(
                f"{path}: name '{name}' must match lowercase ASCII [a-z0-9]+(-[a-z0-9]+)*"
            )

    desc = fm.get("description", "")
    if not desc:
        errors.append(f"{path}: missing frontmatter 'description'")
    else:
        if len(desc) > DESCRIPTION_MAX_CHARS:
            errors.append(
                f"{path}: description has {len(desc)} characters (max {DESCRIPTION_MAX_CHARS})"
            )
        if not WHEN_CLAUSE_RE.search(desc):
            errors.append(
                f"{path}: description must state when to use the skill "
                "(e.g. 'Use it when ...', 'Use whenever ...', 'Use to ...')"
            )

    return errors


def _windows_symlink_placeholder(path: pathlib.Path, expected_target: str) -> bool:
    if path.is_symlink() or not path.is_file():
        return False
    try:
        content = path.read_text(encoding="utf-8").strip()
    except OSError:
        return False
    return content == expected_target


def check_skill_links(root: pathlib.Path) -> list[str]:
    """Checks .agents/skills/<name>/SKILL.md and .claude/skills/<name> symlinks."""
    errors: list[str] = []
    skills_root = root / SKILLS_DIR
    links_root = root / LINKS_DIR

    if not skills_root.is_dir():
        return [f"missing skills directory {SKILLS_DIR}"]
    if not links_root.is_dir():
        return [f"missing symlink directory {LINKS_DIR}"]

    skill_dirs: dict[str, pathlib.Path] = {}
    for entry in sorted(skills_root.iterdir()):
        if entry.is_dir() and not entry.is_symlink():
            skill_dirs[entry.name] = entry
            if not (entry / "SKILL.md").is_file():
                errors.append(f"{SKILLS_DIR}/{entry.name}: missing SKILL.md")
        else:
            errors.append(f"{SKILLS_DIR}/{entry.name}: expected a skill directory")

    if not skill_dirs:
        errors.append(f"{SKILLS_DIR}: no skill directories found")

    seen_links: set[str] = set()
    for entry in sorted(links_root.iterdir()):
        name = entry.name
        seen_links.add(name)
        expected_target = f"../../{SKILLS_DIR}/{name}"

        if _windows_symlink_placeholder(entry, expected_target):
            errors.append(
                f"{LINKS_DIR}/{name}: checked out without symlinks (git config core.symlinks is false)"
            )
            continue

        if not entry.is_symlink():
            errors.append(
                f"{LINKS_DIR}/{name}: must be a relative symlink to {expected_target}, not a plain file/directory"
            )
            continue

        target = os.readlink(entry)
        if target != expected_target:
            errors.append(f"{LINKS_DIR}/{name}: symlink target is '{target}', expected '{expected_target}'")
            continue

        if name not in skill_dirs:
            errors.append(f"{LINKS_DIR}/{name}: dangling or stray symlink (no {SKILLS_DIR}/{name})")
            continue

        if not entry.exists() or entry.resolve() != skill_dirs[name].resolve():
            errors.append(f"{LINKS_DIR}/{name}: symlink does not resolve to {SKILLS_DIR}/{name}")

    for name in sorted(skill_dirs):
        if name not in seen_links:
            errors.append(f"{LINKS_DIR}/{name}: missing symlink to ../../{SKILLS_DIR}/{name}")

    return errors


def check_instruction_links(root: pathlib.Path) -> list[str]:
    """Checks that CLAUDE.md is a regular file and AGENTS.md / GEMINI.md symlink to it."""
    errors: list[str] = []
    claude = root / "CLAUDE.md"
    if claude.is_symlink() or not claude.is_file():
        errors.append("CLAUDE.md must be a regular file")

    for link_name in INSTRUCTION_LINKS:
        link_path = root / link_name
        if not link_path.exists() and not link_path.is_symlink():
            errors.append(f"{link_name}: missing symlink to CLAUDE.md")
            continue
        if _windows_symlink_placeholder(link_path, "CLAUDE.md"):
            errors.append(
                f"{link_name}: checked out without symlinks (git config core.symlinks is false)"
            )
            continue
        if not link_path.is_symlink():
            errors.append(f"{link_name}: must be a symlink to CLAUDE.md, not a regular file")
            continue
        target = os.readlink(link_path)
        if target != "CLAUDE.md":
            errors.append(f"{link_name}: symlink target is '{target}', expected 'CLAUDE.md'")

    return errors


def check_instruction_size(root: pathlib.Path) -> list[str]:
    """Checks that CLAUDE.md is at most INSTRUCTIONS_MAX_BYTES bytes."""
    claude = root / "CLAUDE.md"
    if not claude.is_file():
        return ["CLAUDE.md does not exist"]
    size = len(claude.read_bytes())
    if size > INSTRUCTIONS_MAX_BYTES:
        return [f"CLAUDE.md is {size} bytes (max {INSTRUCTIONS_MAX_BYTES} bytes)"]
    return []


def parse_command_table(defs_text: str) -> dict[str, set[str]]:
    """Parses rust/crates/brulion-cli/src/registry/defs.rs into {spelled_cmd: {--options}}."""
    table: dict[str, set[str]] = {}
    cmd_open_count = 0
    current_cmd: str | None = None
    in_arg = False
    arg_name: str | None = None
    arg_positional: bool | None = None

    def flush_arg() -> None:
        nonlocal in_arg, arg_name, arg_positional
        if in_arg and current_cmd is not None and arg_name is not None:
            if arg_positional is False:
                table[current_cmd].add(option_name(arg_name))
        in_arg = False
        arg_name = None
        arg_positional = None

    for line in defs_text.splitlines():
        stripped = line.strip()
        if stripped.startswith("CommandDef {"):
            flush_arg()
            cmd_open_count += 1
            current_cmd = None
            continue
        if current_cmd is None:
            m = re.match(r'^id:\s*"([^"]+)",?$', stripped)
            if m:
                spelled = m.group(1).replace(".", " ")
                if spelled in table:
                    raise ValueError(f"duplicate command id in defs.rs: {m.group(1)!r}")
                current_cmd = spelled
                table[current_cmd] = set()
                continue
        if "ArgDef {" in stripped:
            flush_arg()
            in_arg = True
            continue
        if in_arg:
            m_name = re.match(r'^name:\s*"([^"]+)",?$', stripped)
            if m_name:
                arg_name = m_name.group(1)
                continue
            m_pos = re.match(r"^positional:\s*(true|false),?$", stripped)
            if m_pos:
                arg_positional = m_pos.group(1) == "true"
                continue
            if stripped.startswith("}"):
                flush_arg()
                continue

    flush_arg()

    if cmd_open_count == 0 or len(table) != cmd_open_count:
        raise ValueError(
            f"defs.rs parse mismatch: saw {cmd_open_count} CommandDef blocks and {len(table)} ids"
        )
    if not any(cmd.startswith("app ") for cmd in table):
        raise ValueError("defs.rs parsed no 'app ...' commands")

    return table


def code_chunks(markdown: str) -> list[str]:
    """Returns lines from fenced code blocks (stripped of ` # ` shell comments) and inline code spans."""
    chunks: list[str] = []
    in_fence = False
    fence_char = ""
    fence_len = 0

    for line in markdown.splitlines():
        fence_match = re.match(r"^\s*(`{3,}|~{3,})", line)
        if fence_match:
            marker = fence_match.group(1)
            if not in_fence:
                in_fence = True
                fence_char = marker[0]
                fence_len = len(marker)
                continue
            if marker[0] == fence_char and len(marker) >= fence_len and not line.strip().strip(fence_char):
                in_fence = False
                continue

        if in_fence:
            stripped = line.strip()
            if not stripped or stripped.startswith("#"):
                continue
            cut = re.split(r"\s+#\s+", stripped, maxsplit=1)[0].strip()
            if cut:
                chunks.append(cut)
        else:
            # Extract inline code spans outside fenced blocks.
            for m in re.finditer(r"`([^`\n]+)`", line):
                span = m.group(1).strip()
                if span:
                    chunks.append(span)

    return chunks


def _tokenize_chunk(chunk: str) -> list[str]:
    """Tokenizes a command chunk, preserving quotes gracefully if unbalanced."""
    # Separate shell operators so we can detect command boundaries reliably.
    spaced = re.sub(r"(&&|\|\||[|;()])", r" \1 ", chunk)
    try:
        return shlex.split(spaced, comments=False)
    except ValueError:
        return spaced.split()


def _is_cli_launcher(token: str) -> bool:
    cleaned = token.strip("\"'").lower()
    return cleaned.endswith("cli") or cleaned.endswith("cli-rs")


CLI_GROUPS = ("app", "wasm", "plugin")


def _extract_cli_invocations(chunk: str) -> list[list[str]]:
    """Finds all `app ...`, `wasm ...`, and `plugin ...` command slices in a code chunk."""
    tokens = _tokenize_chunk(chunk)
    if not tokens:
        return []

    # Split into shell sub-commands at |, ;, &&, ||, (, ).
    segments: list[list[str]] = []
    cur: list[str] = []
    for tok in tokens:
        if tok in ("|", ";", "&&", "||", "(", ")"):
            if cur:
                segments.append(cur)
                cur = []
        else:
            cur.append(tok)
    if cur:
        segments.append(cur)

    invocations: list[list[str]] = []
    for seg in segments:
        idx = 0
        if seg and seg[0] == "$":
            idx = 1
        if idx >= len(seg):
            continue

        # Case 1: chunk starts with `app|wasm|plugin ...`
        if seg[idx] in CLI_GROUPS:
            invocations.append(seg[idx:])
            continue

        # Case 2: follows a word ending in cli or cli-rs with only options/values between.
        for pos in range(idx, len(seg)):
            if _is_cli_launcher(seg[pos]):
                # Scan forward through options (and their optional values) looking for a CLI group.
                j = pos + 1
                while j < len(seg):
                    tok = seg[j]
                    if tok in CLI_GROUPS:
                        invocations.append(seg[j:])
                        break
                    if tok.startswith("-"):
                        j += 1
                        # Consume option value if next token is not another option and not a group.
                        if (
                            j < len(seg)
                            and not seg[j].startswith("-")
                            and seg[j] not in CLI_GROUPS
                            and "=" not in tok
                        ):
                            j += 1
                    else:
                        break
                break

    return invocations


def check_commands(
    files: list[pathlib.Path], table: dict[str, set[str]]
) -> tuple[list[str], int]:
    """Validates every `app …`, `wasm …`, and `plugin …` command and `--option` in skill files."""
    errors: list[str] = []
    checked = 0
    all_cmds = set(table.keys())

    for path in files:
        text = path.read_text(encoding="utf-8")
        for chunk in code_chunks(text):
            for inv in _extract_cli_invocations(chunk):
                group = inv[0]
                if len(inv) < 2:
                    continue
                first_after = inv[1]
                # `app …`, `wasm <command>`, `plugin "Page"` (non-lowercase or placeholder) are skipped.
                if not CMD_WORD_RE.match(first_after):
                    continue

                # Gather consecutive lowercase command words after the group token.
                words = [group]
                k = 1
                while k < len(inv) and CMD_WORD_RE.match(inv[k]):
                    words.append(inv[k])
                    k += 1

                # Longest prefix matching a command in table.
                matched_cmd: str | None = None
                matched_len = 0
                for length in range(len(words), 1, -1):
                    cand = " ".join(words[:length])
                    if cand in all_cmds:
                        matched_cmd = cand
                        matched_len = length
                        break

                if matched_cmd is None:
                    # Allow a group prefix like `app chat` if all words form a valid prefix.
                    group_prefix = " ".join(words) + " "
                    if any(c.startswith(group_prefix) for c in all_cmds):
                        checked += 1
                        continue
                    errors.append(f"{path}: unknown CLI command '{' '.join(words)}' in {chunk!r}")
                    continue

                checked += 1
                allowed_opts = table[matched_cmd] | GLOBAL_OPTIONS
                # Check all --options in the remainder of this invocation.
                for tok in inv[matched_len:]:
                    # Strip bracket wrappers like `[--gone]`
                    cleaned = tok.strip("[]")
                    if cleaned.startswith("--") and len(cleaned) > 2:
                        opt = cleaned.split("=", 1)[0]
                        if re.match(r"^--[a-z][a-z0-9-]*$", opt) and opt not in allowed_opts:
                            errors.append(
                                f"{path}: unknown option '{opt}' for '{matched_cmd}' in {chunk!r}"
                            )

    return errors, checked


SHIPPED_REQUIRED_FILES = (
    "packaging/agent/brulion/SKILL.md",
    "packaging/agent/brulion/references/cli-mcp-reference.md",
    "packaging/agent/brulion-extensions/SKILL.md",
    "packaging/agent/brulion-extensions/references/abi-v2-reference.md",
)

SHIPPED_STALE_PATTERNS = (
    (r"Settings → Application", "stale Settings → Application path (must be Settings → System)"),
    (r"\bLuau console\b", "stale Luau console claim"),
    (r"\bruns Luau\b", "stale runs Luau claim"),
    (r"loads an extension's Luau", "stale Luau live-load claim"),
)


def check_shipped_skills(root: pathlib.Path) -> list[str]:
    """Verifies shipped user-facing agent skills and their Nix packaging."""
    errors: list[str] = []
    for rel in SHIPPED_REQUIRED_FILES:
        p = root / rel
        if not p.is_file():
            errors.append(f"missing required shipped skill file: {rel}")
            continue
        text = p.read_text(encoding="utf-8")
        for pat, msg in SHIPPED_STALE_PATTERNS:
            if re.search(pat, text):
                errors.append(f"{rel}: {msg}")

    cli_nix = root / "nix/packages/cli-rs.nix"
    if cli_nix.is_file():
        nix_text = cli_nix.read_text(encoding="utf-8")
        if "../../packaging/agent\n" not in nix_text and "../../packaging/agent " not in nix_text:
            errors.append("nix/packages/cli-rs.nix: must include ../../packaging/agent in fileset")
        for skill in ("brulion/SKILL.md", "brulion-extensions/SKILL.md"):
            if skill not in nix_text:
                errors.append(f"nix/packages/cli-rs.nix: must verify installed {skill}")
    return errors


def check_routing(root: pathlib.Path) -> list[str]:
    """Checks CLAUDE.md's `## Skills` routing items against .agents/skills and existing paths."""
    errors: list[str] = []
    claude = root / "CLAUDE.md"
    if not claude.is_file():
        return ["CLAUDE.md does not exist"]

    skills_root = root / SKILLS_DIR
    skill_names = (
        {p.name for p in skills_root.iterdir() if p.is_dir() and not p.is_symlink()}
        if skills_root.is_dir()
        else set()
    )

    lines = claude.read_text(encoding="utf-8").splitlines()
    start_idx = None
    for idx, line in enumerate(lines):
        if line.strip() == ROUTING_HEADING:
            start_idx = idx + 1
            break
    if start_idx is None:
        return [f"CLAUDE.md: missing routing section '{ROUTING_HEADING}'"]

    section_lines: list[str] = []
    for line in lines[start_idx:]:
        if line.startswith("## "):
            break
        section_lines.append(line)

    # Collect bullet items (lines starting with `* `).
    items: list[str] = []
    for line in section_lines:
        if line.startswith("* "):
            items.append(line)
        elif items and line.startswith("  "):
            items[-1] += " " + line.strip()

    if not items:
        return [f"CLAUDE.md '{ROUTING_HEADING}': no routing list items found"]

    referenced_skills: set[str] = set()
    for item in items:
        if not item.startswith("* When "):
            errors.append(f"CLAUDE.md '{ROUTING_HEADING}': item must start with '* When ': {item!r}")
        spans = [m.group(1).strip() for m in re.finditer(r"`([^`\n]+)`", item)]
        if not spans:
            errors.append(f"CLAUDE.md '{ROUTING_HEADING}': item has no inline code span: {item!r}")
            continue
        for span in spans:
            if "/" not in span and "." not in span:
                referenced_skills.add(span)
                if span not in skill_names:
                    errors.append(
                        f"CLAUDE.md '{ROUTING_HEADING}': routed skill '{span}' not found in {SKILLS_DIR}/"
                    )
            else:
                first_word = span.split()[0]
                if ("/" in first_word or first_word.endswith(".md")) and not any(
                    ch in first_word for ch in "<>*{"
                ):
                    target = root / first_word.rstrip("/")
                    if not target.exists():
                        errors.append(
                            f"CLAUDE.md '{ROUTING_HEADING}': routed path '{first_word}' does not exist"
                        )

    for skill in sorted(skill_names - referenced_skills):
        errors.append(f"CLAUDE.md '{ROUTING_HEADING}': skill '{skill}' is not named in any routing item")

    return errors


def check_paths(root: pathlib.Path, files: list[pathlib.Path]) -> list[str]:
    """Checks that repository-relative paths referenced in skill code chunks exist."""
    errors: list[str] = []
    root_entries = {p.name for p in root.iterdir()}

    for path in files:
        text = path.read_text(encoding="utf-8")
        for chunk in code_chunks(text):
            for raw_tok in re.split(r"[\s,;()\"'=]+", chunk):
                tok = raw_tok.strip("[]`")
                if not tok or "/" not in tok:
                    continue
                if tok.startswith("/") or "://" in tok:
                    continue
                if any(ch in tok for ch in "<>*{$…~"):
                    continue
                # Remove trailing :line, #anchor, or punctuation.
                cleaned = re.sub(r"(?:#[^\s]*|:\d+(?:-\d+)?)$", "", tok)
                cleaned = cleaned.rstrip(".,:;")
                if not cleaned or "/" not in cleaned:
                    continue
                first_seg = cleaned.split("/", 1)[0]
                if first_seg not in root_entries:
                    continue
                if any(cleaned.startswith(prefix) for prefix in BUILD_OUTPUTS):
                    continue
                if not (root / cleaned).exists():
                    errors.append(f"{path}: referenced path '{cleaned}' does not exist")

    return errors


def check_workflow_facts(root: pathlib.Path, files: list[pathlib.Path]) -> list[str]:
    """Checks `gh workflow run <file>.yml` and `gh run download ... -n <artifact>` facts."""
    errors: list[str] = []
    wf_dir = root / ".github" / "workflows"
    wf_texts: dict[str, str] = {}
    if wf_dir.is_dir():
        for wf in wf_dir.glob("*.yml"):
            wf_texts[wf.name] = wf.read_text(encoding="utf-8")

    for path in files:
        text = path.read_text(encoding="utf-8")
        for chunk in code_chunks(text):
            m_wf = re.search(r"\bgh\s+workflow\s+run\s+([A-Za-z0-9_.-]+\.yml)\b", chunk)
            if m_wf:
                wf_name = m_wf.group(1)
                if wf_name not in wf_texts:
                    errors.append(f"{path}: workflow '{wf_name}' not found in .github/workflows/")

            if re.search(r"\bgh\s+run\s+download\b", chunk):
                for m_art in re.finditer(r"(?:^|\s)-n\s+([^\s\"']+)", chunk):
                    artifact = m_art.group(1).strip("\"'")
                    if "<" in artifact or ">" in artifact:
                        continue
                    if not any(artifact in body for body in wf_texts.values()):
                        errors.append(
                            f"{path}: artifact '{artifact}' not found in any .github/workflows/*.yml"
                        )

    return errors


# Copied from tests/scripts/tst_mobile_qa_manifest.py so --object-name checks match the same
# frontend `data-testid` discovery rules.
def extract_frontend_testids(web_src: pathlib.Path) -> set[str]:
    """Extracts literal `data-testid`, template-prefix `data-testid`, and literal `id` tokens in web/src."""
    found: set[str] = set()
    if not web_src.exists():
        return found
    for path in web_src.rglob("*.tsx"):
        if path.name.endswith(".test.tsx"):
            continue
        text = path.read_text(encoding="utf-8")
        found.update(re.findall(r"data-testid\s*=\s*['\"]([A-Za-z0-9_-]+)['\"]", text))
        found.update(re.findall(r"data-testid\s*=\s*\{`([A-Za-z0-9_-]+)\$\{", text))
        found.update(re.findall(r"\b(?:id|const\s+[A-Z0-9_]+_ID)\s*=\s*['\"]([A-Za-z0-9_-]+)['\"]", text))
        found.update(re.findall(r"toolbarId\s*=\s*`([A-Za-z0-9_-]+)\$\{", text))
    return found


def testid_matches_source(testid: str, source_testids: set[str]) -> bool:
    if testid in source_testids:
        return True
    if testid.endswith("*"):
        prefix = testid[:-1]
        return any(s == prefix or s.startswith(prefix) for s in source_testids)
    # Match concrete indexed testids like `image-toolbar-0` against prefix `image-toolbar-`
    m = re.match(r"^([A-Za-z0-9_-]+-)\d+$", testid)
    if m and m.group(1) in source_testids:
        return True
    return False


def check_object_names(root: pathlib.Path, files: list[pathlib.Path]) -> list[str]:
    """Checks that every literal `--object-name <id>` in skill chunks exists in web/src/**/*.tsx."""
    errors: list[str] = []
    source_testids = extract_frontend_testids(root / "web" / "src")

    for path in files:
        text = path.read_text(encoding="utf-8")
        for chunk in code_chunks(text):
            for m in re.finditer(r"--object-name(?:=|\s+)([^\s\"'`]+)", chunk):
                obj_id = m.group(1).strip("[].,;)")
                if not OBJECT_NAME_RE.match(obj_id):
                    continue
                if not testid_matches_source(obj_id, source_testids):
                    errors.append(
                        f"{path}: --object-name '{obj_id}' not found in web/src/**/*.tsx"
                    )

    return errors


def collect_skill_markdown_files(root: pathlib.Path) -> tuple[list[pathlib.Path], list[pathlib.Path]]:
    """Returns (skill_entry_files, all_skill_markdown_files) under .agents/skills and packaging/agent."""
    skill_entries: list[pathlib.Path] = []
    all_md: list[pathlib.Path] = []
    for rel_dir in (SKILLS_DIR, SHIPPED_DIR):
        base = root / rel_dir
        if not base.is_dir():
            continue
        for md in sorted(base.rglob("*.md")):
            all_md.append(md)
            if md.name == "SKILL.md" and md.parent.parent == base:
                skill_entries.append(md)
    return skill_entries, all_md


def _make_sample_defs() -> str:
    return """
pub(super) static COMMANDS: &[CommandDef] = &[
    CommandDef {
        id: "app.state",
        summary: "State",
        help: "",
        args: &[],
        writes: false,
    },
    CommandDef {
        id: "app.wait",
        summary: "Wait",
        help: "",
        args: &[
            ArgDef {
                name: "objectName",
                ty: ArgType::String,
                help: "",
                required: false,
                positional: false,
            },
            ArgDef {
                name: "gone",
                ty: ArgType::Bool,
                help: "",
                required: false,
                positional: false,
            },
        ],
        writes: false,
    },
    CommandDef {
        id: "app.chat.schedule.add",
        summary: "Add schedule",
        help: "",
        args: &[],
        writes: true,
    },
    CommandDef {
        id: "wasm.inspect",
        summary: "Inspect",
        help: "",
        args: &[ArgDef {
            name: "app",
            ty: ArgType::Bool,
            help: "",
            required: false,
            positional: false,
        }],
        writes: false,
    },
    CommandDef {
        id: "plugin.new",
        summary: "New plugin",
        help: "",
        args: &[
            ArgDef {
                name: "lang",
                ty: ArgType::Enum,
                help: "",
                required: true,
                positional: false,
            },
        ],
        writes: true,
    },
];
"""


def _write_valid_fixture(root: pathlib.Path) -> None:
    (root / SKILLS_DIR / "demo").mkdir(parents=True)
    (root / LINKS_DIR).mkdir(parents=True)
    (root / SKILLS_DIR / "demo" / "SKILL.md").write_text(
        "---\n"
        "name: demo\n"
        "description: Zażółć gęślą jaźń. Use it when adding text.\n"
        "---\n\n"
        "```bash\n"
        "scripts/app-control.sh cli app wait --object-name demo-btn --gone\n"
        "```\n",
        encoding="utf-8",
    )
    os.symlink("../../.agents/skills/demo", root / LINKS_DIR / "demo")
    (root / "CLAUDE.md").write_text(
        "# Instructions\n\n## Skills\n\n* When testing, load `demo`.\n",
        encoding="utf-8",
    )
    os.symlink("CLAUDE.md", root / "AGENTS.md")
    os.symlink("CLAUDE.md", root / "GEMINI.md")
    (root / "scripts").mkdir(parents=True)
    (root / "scripts" / "app-control.sh").write_text("#!/bin/sh\n", encoding="utf-8")
    (root / ".github" / "workflows").mkdir(parents=True)
    (root / ".github" / "workflows" / "tauri-desktop.yml").write_text(
        "name: brulion-tauri-linux-x86_64\n", encoding="utf-8"
    )
    (root / "web" / "src").mkdir(parents=True)
    (root / "web" / "src" / "Demo.tsx").write_text(
        'export const Demo = () => <button data-testid="demo-btn" />;\n',
        encoding="utf-8",
    )


def run_self_tests() -> None:
    # 1. Symlink checks (links + instruction links).
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        _write_valid_fixture(root)
        expect("self-test: valid fixture passes check_skill_links", not check_skill_links(root))
        expect("self-test: valid fixture passes check_instruction_links", not check_instruction_links(root))

        # Missing link
        (root / LINKS_DIR / "demo").unlink()
        expect("self-test: missing skill link fails", bool(check_skill_links(root)))

        # Link to another skill
        os.symlink("../../.agents/skills/other", root / LINKS_DIR / "demo")
        expect("self-test: link to wrong skill fails", bool(check_skill_links(root)))

        # Absolute link
        (root / LINKS_DIR / "demo").unlink()
        os.symlink(str(root / SKILLS_DIR / "demo"), root / LINKS_DIR / "demo")
        expect("self-test: absolute skill link fails", bool(check_skill_links(root)))

        # Dangling link
        (root / LINKS_DIR / "demo").unlink()
        os.symlink("../../.agents/skills/demo", root / LINKS_DIR / "demo")
        os.symlink("../../.agents/skills/ghost", root / LINKS_DIR / "ghost")
        expect("self-test: dangling skill link fails", bool(check_skill_links(root)))
        (root / LINKS_DIR / "ghost").unlink()

        # Copied directory in place of link
        (root / LINKS_DIR / "demo").unlink()
        (root / LINKS_DIR / "demo").mkdir()
        expect("self-test: plain directory in .claude/skills fails", bool(check_skill_links(root)))
        (root / LINKS_DIR / "demo").rmdir()

        # Windows checkout placeholder file
        (root / LINKS_DIR / "demo").write_text("../../.agents/skills/demo\n", encoding="utf-8")
        win_errs = check_skill_links(root)
        expect(
            "self-test: Windows placeholder file gives core.symlinks message",
            any("core.symlinks" in e for e in win_errs),
            str(win_errs),
        )
        (root / LINKS_DIR / "demo").unlink()
        os.symlink("../../.agents/skills/demo", root / LINKS_DIR / "demo")

        # GEMINI.md as a copy instead of symlink
        (root / "GEMINI.md").unlink()
        (root / "GEMINI.md").write_text("# copy\n", encoding="utf-8")
        expect("self-test: GEMINI.md copy fails", bool(check_instruction_links(root)))
        (root / "GEMINI.md").unlink()
        os.symlink("CLAUDE.md", root / "GEMINI.md")
        expect("self-test: mended links pass", not check_skill_links(root) and not check_instruction_links(root))

    # 2. Frontmatter checks.
    with tempfile.TemporaryDirectory() as tmp:
        base = pathlib.Path(tmp)

        def write_skill(dirname: str, content: str, raw_bytes: bytes | None = None) -> pathlib.Path:
            d = base / dirname
            d.mkdir(parents=True, exist_ok=True)
            p = d / "SKILL.md"
            if raw_bytes is not None:
                p.write_bytes(raw_bytes)
            else:
                p.write_text(content, encoding="utf-8")
            return p

        p_ok = write_skill(
            "pl-ok",
            "---\nname: pl-ok\ndescription: Zażółć gęślą jaźń. Use it when adding text.\n---\n",
        )
        expect("self-test: Polish description with when-clause passes", not check_skill_file(p_ok))

        p_crlf = write_skill(
            "crlf-ok",
            "---\r\nname: crlf-ok\r\ndescription: Works on CRLF. Use to verify.\r\n---\r\nBody\r\n",
        )
        expect("self-test: CRLF skill passes", not check_skill_file(p_crlf))

        p_mismatch = write_skill(
            "dir-a",
            "---\nname: dir-b\ndescription: Use when testing.\n---\n",
        )
        expect("self-test: name differing from directory fails", bool(check_skill_file(p_mismatch)))

        p_nonascii = write_skill(
            "żółw",
            "---\nname: żółw\ndescription: Use when testing.\n---\n",
        )
        expect("self-test: non-ASCII skill name fails", bool(check_skill_file(p_nonascii)))

        p_upper = write_skill(
            "BadName",
            "---\nname: BadName\ndescription: Use when testing.\n---\n",
        )
        expect("self-test: uppercase skill name fails", bool(check_skill_file(p_upper)))

        p_nofm = write_skill("no-fm", "# Just markdown\n")
        expect("self-test: missing frontmatter fails", bool(check_skill_file(p_nofm)))

        p_noclose = write_skill("no-close", "---\nname: no-close\ndescription: Use when testing.\n")
        expect("self-test: unclosed frontmatter fails", bool(check_skill_file(p_noclose)))

        p_dup = write_skill(
            "dup-key",
            "---\nname: dup-key\nname: dup-key\ndescription: Use when testing.\n---\n",
        )
        expect("self-test: duplicate frontmatter key fails", bool(check_skill_file(p_dup)))

        p_colon = write_skill(
            "colon", "---\nname: colon\ndescription: Checks text: its words. Use when testing.\n---\n"
        )
        expect("self-test: unquoted ': ' in a value fails", bool(check_skill_file(p_colon)))
        p_quoted = write_skill(
            "quoted", '---\nname: quoted\ndescription: "Checks text: its words. Use when testing."\n---\n'
        )
        expect("self-test: quoted ': ' in a value passes", not check_skill_file(p_quoted))

        p_nodesc = write_skill("no-desc", "---\nname: no-desc\n---\n")
        expect("self-test: missing description fails", bool(check_skill_file(p_nodesc)))

        p_nowhen = write_skill("no-when", "---\nname: no-when\ndescription: Does things nicely.\n---\n")
        expect("self-test: description without when-clause fails", bool(check_skill_file(p_nowhen)))

        p_empty = write_skill("empty-skill", "")
        expect("self-test: empty skill file fails", bool(check_skill_file(p_empty)))

        prefix = "Use when "
        desc_1024 = prefix + ("ż" * (1024 - len(prefix)))
        desc_1025 = prefix + ("ż" * (1025 - len(prefix)))
        p_1024 = write_skill("len-1024", f"---\nname: len-1024\ndescription: {desc_1024}\n---\n")
        p_1025 = write_skill("len-1025", f"---\nname: len-1025\ndescription: {desc_1025}\n---\n")
        expect(
            "self-test: 1024 multi-byte chars pass, 1025 fail",
            not check_skill_file(p_1024) and bool(check_skill_file(p_1025)),
        )

    # 3. Command table & invocation checks.
    table = parse_command_table(_make_sample_defs())
    expect("self-test: parse_command_table parses sample defs", "app chat schedule add" in table)
    expect(
        "self-test: parse_command_table converts camelCase option",
        "--object-name" in table["app wait"] and "--gone" in table["app wait"],
    )

    dup_raised = False
    try:
        parse_command_table(
            'CommandDef {\n id: "app.state",\n}\nCommandDef {\n id: "app.state",\n}\n'
        )
    except ValueError:
        dup_raised = True
    expect("self-test: duplicate id in defs raises", dup_raised)

    no_app_raised = False
    try:
        parse_command_table('CommandDef {\n id: "page.list",\n}\n')
    except ValueError:
        no_app_raised = True
    expect("self-test: defs without app.* id raises", no_app_raised)

    with tempfile.TemporaryDirectory() as tmp:
        md = pathlib.Path(tmp) / "SKILL.md"
        md.write_text(
            "The app opens cleanly in prose.\n\n"
            "```bash\n"
            "npm run build   # the frontend the app embeds\n"
            "brulion-cli app chat schedule add\n"
            "brulion-cli app chat\n"
            "scripts/app-control.sh cli --name qa app …\n"
            "scripts/app-control.sh cli app wait --object-name x --gone\n"
            "```\n",
            encoding="utf-8",
        )
        errs, count = check_commands([md], table)
        expect("self-test: valid commands, group prefix, comments, and prose pass", not errs and count >= 3, str(errs))

        md.write_text("```bash\nbrulion-cli app teleport now\n```\n", encoding="utf-8")
        errs, _ = check_commands([md], table)
        expect(
            "self-test: unknown command fails and names it",
            any("app teleport now" in e for e in errs),
            str(errs),
        )

        md.write_text("```bash\nbrulion-cli app chat bogus\n```\n", encoding="utf-8")
        errs, _ = check_commands([md], table)
        expect("self-test: unknown subcommand fails", bool(errs))

        md.write_text("```bash\nbrulion-cli app wait --forever\n```\n", encoding="utf-8")
        errs, _ = check_commands([md], table)
        expect("self-test: unknown option fails", any("--forever" in e for e in errs), str(errs))

        md.write_text(
            "```bash\nbrulion-cli wasm inspect --app\nbrulion-cli plugin new demo --lang blood\n```\n",
            encoding="utf-8",
        )
        errs, count = check_commands([md], table)
        expect("self-test: valid wasm/plugin commands pass", not errs and count == 2, str(errs))

        md.write_text("```bash\nbrulion-cli plugin warp demo\n```\n", encoding="utf-8")
        errs, _ = check_commands([md], table)
        expect("self-test: unknown plugin subcommand fails", any("plugin warp" in e for e in errs), str(errs))

        md.write_text("```bash\nbrulion-cli wasm inspect --bogus\n```\n", encoding="utf-8")
        errs, _ = check_commands([md], table)
        expect("self-test: unknown wasm option fails", any("--bogus" in e for e in errs), str(errs))

    # 3b. Shipped skills & Nix packaging checks.
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        for rel in SHIPPED_REQUIRED_FILES:
            p = root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text("# Clean skill\nSettings → System\n", encoding="utf-8")
        (root / "nix/packages").mkdir(parents=True, exist_ok=True)
        (root / "nix/packages/cli-rs.nix").write_text(
            "../../packaging/agent\nbrulion/SKILL.md\nbrulion-extensions/SKILL.md\n",
            encoding="utf-8",
        )
        expect("self-test: valid shipped skills pass", not check_shipped_skills(root))

        (root / "packaging/agent/brulion/SKILL.md").write_text(
            "Open Settings → Application\n", encoding="utf-8"
        )
        expect("self-test: stale Settings → Application in shipped skill fails", bool(check_shipped_skills(root)))

        (root / "packaging/agent/brulion-extensions/SKILL.md").unlink()
        expect("self-test: missing brulion-extensions skill fails", bool(check_shipped_skills(root)))

    # 4. Instruction size (bytes, not characters).
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        (root / "CLAUDE.md").write_bytes(b"a" * 30_000)
        expect("self-test: 30,000 bytes CLAUDE.md passes", not check_instruction_size(root))
        (root / "CLAUDE.md").write_text("ż" * 15_001, encoding="utf-8")
        expect(
            "self-test: 15,001 'ż' (30,002 bytes) CLAUDE.md fails",
            bool(check_instruction_size(root)),
        )

    # 5. Routing checks.
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        _write_valid_fixture(root)
        expect("self-test: valid routing passes", not check_routing(root))

        (root / "CLAUDE.md").write_text("# No skills heading\n", encoding="utf-8")
        expect("self-test: missing ## Skills fails", bool(check_routing(root)))

        (root / "CLAUDE.md").write_text(
            "## Skills\n\n* When testing, load `demo` and `ghost`.\n", encoding="utf-8"
        )
        expect("self-test: routing to missing skill fails", bool(check_routing(root)))

        (root / "CLAUDE.md").write_text(
            "## Skills\n\n* When testing, load `demo` (`docs/MISSING.md`).\n", encoding="utf-8"
        )
        expect("self-test: routing to missing path fails", bool(check_routing(root)))

        (root / SKILLS_DIR / "unrouted").mkdir(parents=True)
        (root / "CLAUDE.md").write_text("## Skills\n\n* When testing, load `demo`.\n", encoding="utf-8")
        expect("self-test: unrouted skill fails", bool(check_routing(root)))
        (root / SKILLS_DIR / "unrouted").rmdir()

        (root / ".claude" / "rules").mkdir(parents=True, exist_ok=True)
        (root / ".claude" / "rules" / "design.md").write_text("# Design rules\n", encoding="utf-8")
        (root / "CLAUDE.md").write_text(
            "## Skills\n\n"
            "* When testing, load `demo`.\n"
            "* When changing the look, read `.claude/rules/design.md`.\n",
            encoding="utf-8",
        )
        expect("self-test: path-only rule item passes when file exists", not check_routing(root))

    # 6. Path, workflow, and --object-name checks.
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        _write_valid_fixture(root)
        md = root / SKILLS_DIR / "demo" / "SKILL.md"
        md.write_text(
            "---\nname: demo\ndescription: Use when testing.\n---\n\n"
            "`scripts/app-control.sh` `rust/target/release/brulion-cli-rs` "
            "`docs/guide/{en,pl,de}/` `tests/**/*.test.mjs` `journals/2026-12-20.md` "
            "`Dom.md` `/tmp/x.png` `https://example.com/a/b`\n\n"
            "```bash\n"
            "gh workflow run tauri-desktop.yml --ref main\n"
            "gh run download 123 -n brulion-tauri-linux-x86_64\n"
            "scripts/app-control.sh cli app click --object-name demo-btn\n"
            "```\n",
            encoding="utf-8",
        )
        expect("self-test: valid paths pass", not check_paths(root, [md]))
        expect("self-test: valid workflow facts pass", not check_workflow_facts(root, [md]))
        expect("self-test: valid --object-name passes", not check_object_names(root, [md]))

        md.write_text("`scripts/nope.sh`\n", encoding="utf-8")
        expect("self-test: missing repo path fails", bool(check_paths(root, [md])))

        md.write_text("```bash\ngh workflow run missing.yml\n```\n", encoding="utf-8")
        expect("self-test: missing workflow fails", bool(check_workflow_facts(root, [md])))

        md.write_text("```bash\ngh run download 1 -n bogus-artifact\n```\n", encoding="utf-8")
        expect("self-test: unknown artifact name fails", bool(check_workflow_facts(root, [md])))

        md.write_text("```bash\napp click --object-name nonexistent-id\n```\n", encoding="utf-8")
        expect("self-test: unknown --object-name fails", bool(check_object_names(root, [md])))


def main() -> int:
    run_self_tests()

    skill_entries, all_md = collect_skill_markdown_files(ROOT)
    expect("skill entry files found", len(skill_entries) > 0, f"found {len(skill_entries)}")

    fm_errors: list[str] = []
    for entry in skill_entries:
        fm_errors.extend(check_skill_file(entry))
    expect(
        f"skill frontmatter and line limits ({len(skill_entries)} skills)",
        not fm_errors,
        "; ".join(fm_errors),
    )

    link_errors = check_skill_links(ROOT)
    links_count = sum(1 for p in (ROOT / LINKS_DIR).iterdir()) if (ROOT / LINKS_DIR).is_dir() else 0
    expect("skill symlinks (.claude/skills -> .agents/skills)", not link_errors, "; ".join(link_errors))

    inst_link_errors = check_instruction_links(ROOT)
    expect("instruction symlinks (AGENTS.md, GEMINI.md -> CLAUDE.md)", not inst_link_errors, "; ".join(inst_link_errors))

    size_errors = check_instruction_size(ROOT)
    claude_bytes = len((ROOT / "CLAUDE.md").read_bytes()) if (ROOT / "CLAUDE.md").is_file() else 0
    expect(
        f"CLAUDE.md size <= {INSTRUCTIONS_MAX_BYTES} bytes ({claude_bytes} bytes)",
        not size_errors,
        "; ".join(size_errors),
    )

    routing_errors = check_routing(ROOT)
    expect("CLAUDE.md ## Skills routing", not routing_errors, "; ".join(routing_errors))

    defs_path = ROOT / COMMAND_TABLE
    table = parse_command_table(defs_path.read_text(encoding="utf-8"))
    cmd_errors, cmd_count = check_commands(all_md, table)
    expect(
        f"CLI app/wasm/plugin commands and options in skills ({cmd_count} checked)",
        not cmd_errors,
        "; ".join(cmd_errors),
    )

    shipped_errors = check_shipped_skills(ROOT)
    expect("shipped agent skills and Nix packaging", not shipped_errors, "; ".join(shipped_errors))

    path_errors = check_paths(ROOT, all_md)
    expect("repository paths referenced in skills", not path_errors, "; ".join(path_errors))

    wf_errors = check_workflow_facts(ROOT, all_md)
    expect("workflow and artifact facts referenced in skills", not wf_errors, "; ".join(wf_errors))

    obj_errors = check_object_names(ROOT, all_md)
    expect("--object-name testids referenced in skills", not obj_errors, "; ".join(obj_errors))

    print()
    summary = (
        f"skills={len(skill_entries)}, links={links_count + len(INSTRUCTION_LINKS)}, "
        f"commands={cmd_count}, claude_bytes={claude_bytes}"
    )
    if failed:
        print(f"tst_agent_skills: FAILED ({failed} failure(s); {summary})")
        return 1
    print(f"tst_agent_skills: all passed ({summary})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
