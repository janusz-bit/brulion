#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Static parity check between the web frontend (`web/src/`) and the Tauri shell (`src-tauri/`):

  (a) Every `invoke(...)` command name is registered in `src-tauri/src/lib.rs` (`generate_handler!`),
      in `brulion-android` (`COMMANDS`, `generate_handler!`, `permissions/default.toml`), or in the
      pinned third-party plugin table (initialised in `lib.rs` and allowed in `capabilities/`).
  (b) Every argument key a call site can send is declared by the Rust `#[tauri::command]` signature
      (catching silently dropped camelCase/snake_case keys), and every required Rust parameter is
      supplied by the call site.
  (c) Every `brulion:*` DOM window event dispatched (`new CustomEvent` / `new Event`) has a listener
      (`addEventListener`), and every listened `brulion:*` event has a dispatcher in `web/src/` or
      in native Kotlin/Rust code under `src-tauri/`.
  (d) Every allow-list entry must match at least one live site (stale entries fail).

Runs self-tests on broken and sound fixtures first, then checks the repository.
Zero external dependencies (Python 3 stdlib only).
Usage: python3 tests/scripts/tst_ipc_parity.py [repository root]
"""

from __future__ import annotations

import json
import pathlib
import re
import sys
from dataclasses import dataclass

ROOT = pathlib.Path(
    sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]
).resolve()

# --- Allow-lists (stale entries fail the check) -------------------------------------------------

# A helper builds the name; its callers' literals are read and checked like any plugin command.
DYNAMIC_COMMANDS: dict[tuple[str, str], str] = {
    ("web/src/rpc/nativeBridge/android.ts", "checkAndroidPermissionCommand"): (
        "four Android permission probes share one helper that takes the command's name"
    ),
}

# Plugins whose Rust is not in this repository: plugin -> command -> (required, optional) keys.
# Read in tauri-plugin-dialog 2.8.4 and tauri-plugin-opener 2.7.3 (src-tauri/Cargo.lock).
THIRD_PARTY_COMMANDS: dict[str, dict[str, tuple[set[str], set[str]]]] = {
    "dialog": {"open": ({"options"}, set())},
    "opener": {
        "open_url": ({"url"}, {"with"}),
        "open_path": ({"path"}, {"with"}),
        "reveal_item_in_dir": ({"paths"}, set()),
    },
}

DYNAMIC_ARGUMENTS: dict[tuple[str, str], str] = {}

DYNAMIC_EVENT_SITES: dict[str, str] = {
    "web/src/shell/ipcDomInput.ts": (
        "the remote control's input synthesizer: DOM event types of the request"
    ),
    "web/src/views/BasesView.tsx": "clipboard events from a local list of standard names",
}

EVENTS_WITHOUT_LISTENER: dict[str, str] = {}
EVENTS_WITHOUT_DISPATCHER: dict[str, str] = {}

# --- Test harness -------------------------------------------------------------------------------

failed = 0


def expect(what: str, ok: object, detail: str = "") -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        suffix = f" ({detail})" if detail else ""
        print(f"FAIL!  : {what}{suffix}")
        failed += 1


def line_of(text: str, pos: int) -> int:
    return text.count("\n", 0, pos) + 1


# --- TypeScript blanking scanner ----------------------------------------------------------------

_REGEX_PREV_KEYWORDS = frozenset(
    {
        "return",
        "case",
        "throw",
        "in",
        "of",
        "typeof",
        "void",
        "delete",
        "new",
        "else",
        "do",
        "yield",
        "await",
        "export",
        "default",
    }
)


def _prev_sig_token(text: str, pos: int) -> tuple[str, str]:
    """Returns (kind, value) of the last non-whitespace token before `pos`."""
    j = pos - 1
    while j >= 0 and text[j] in " \t\r\n":
        j -= 1
    if j < 0:
        return ("start", "")
    ch = text[j]
    if ch.isalnum() or ch in "_$":
        end = j + 1
        while j >= 0 and (text[j].isalnum() or text[j] in "_$"):
            j -= 1
        return ("word", text[j + 1 : end])
    if j >= 1 and text[j - 1 : j + 1] in ("++", "--", "=>", "</"):
        return ("punct", text[j - 1 : j + 1])
    return ("punct", ch)


def _can_start_regex(text: str, pos: int) -> bool:
    """Heuristic distinguishing a JS/TS regex literal from division or JSX closing tags."""
    if pos + 1 < len(text) and text[pos + 1] in ("/", "*"):
        return False
    # JSX closing tag `</Tag>` or fragment `</>`
    if pos > 0 and text[pos - 1] == "<":
        return False
    kind, val = _prev_sig_token(text, pos)
    if kind == "start":
        return True
    if kind == "word":
        return val in _REGEX_PREV_KEYWORDS
    if val in (")", "]", "}", "++", "--", '"', "'", "`"):
        return False
    return True


def mask_ts(text: str) -> str:
    """Replaces comments, string/template bodies, and regex literals with spaces, keeping newlines
    and code inside `${...}` template interpolations. Preserves length 1:1."""
    n = len(text)
    out = list(text)
    i = 0
    # Stack of brace depths for active template `${...}` expressions
    template_brace_stack: list[int] = []

    def blank_char(idx: int) -> None:
        if out[idx] != "\n":
            out[idx] = " "

    def scan_template_tail(start: int) -> int:
        """Scans template characters after `` ` `` or `}` until `` ` `` or `${` or EOF."""
        k = start
        while k < n:
            c = text[k]
            if c == "\\":
                blank_char(k)
                if k + 1 < n:
                    blank_char(k + 1)
                k += 2
                continue
            if c == "`":
                blank_char(k)
                return k + 1
            if c == "$" and k + 1 < n and text[k + 1] == "{":
                blank_char(k)
                blank_char(k + 1)
                template_brace_stack.append(1)
                return k + 2
            blank_char(k)
            k += 1
        return k

    while i < n:
        c = text[i]
        # Line comment
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                blank_char(i)
                i += 1
            continue
        # Block comment
        if c == "/" and i + 1 < n and text[i + 1] == "*":
            blank_char(i)
            blank_char(i + 1)
            i += 2
            while i < n:
                if text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    blank_char(i)
                    blank_char(i + 1)
                    i += 2
                    break
                blank_char(i)
                i += 1
            continue
        # Single / double quoted strings
        if c in ("'", '"'):
            quote = c
            blank_char(i)
            i += 1
            while i < n:
                if text[i] == "\\":
                    blank_char(i)
                    if i + 1 < n:
                        blank_char(i + 1)
                    i += 2
                    continue
                if text[i] == quote:
                    blank_char(i)
                    i += 1
                    break
                if text[i] == "\n":
                    break
                blank_char(i)
                i += 1
            continue
        # Template literal
        if c == "`":
            blank_char(i)
            i = scan_template_tail(i + 1)
            continue
        # Brace tracking for template `${...}`
        if template_brace_stack:
            if c == "{":
                template_brace_stack[-1] += 1
                i += 1
                continue
            if c == "}":
                template_brace_stack[-1] -= 1
                if template_brace_stack[-1] == 0:
                    template_brace_stack.pop()
                    blank_char(i)
                    i = scan_template_tail(i + 1)
                    continue
                i += 1
                continue
        # Regex literal
        if c == "/" and _can_start_regex(text, i):
            j = i + 1
            in_class = False
            closed = False
            while j < n:
                rc = text[j]
                if rc == "\n":
                    break
                if rc == "\\":
                    j += 2
                    continue
                if rc == "[":
                    in_class = True
                elif rc == "]" and in_class:
                    in_class = False
                elif rc == "/" and not in_class:
                    closed = True
                    j += 1
                    while j < n and text[j].isalpha():
                        j += 1
                    break
                j += 1
            if closed:
                for k in range(i, j):
                    blank_char(k)
                i = j
                continue
        i += 1

    return "".join(out)


def mask_jsx_text(text: str, masked: str) -> str:
    """Blanks plain JSX text segments like `>invoke("a")<` in .tsx files so they are not misread
    as call sites. Scans text between a JSX tag close `>` and the next `<` or `{`."""
    out = list(masked)
    n = len(masked)
    i = 0
    while i < n:
        if masked[i] == ">":
            prev = masked[i - 1] if i > 0 else ""
            if prev not in ("=", "-", " "):
                j = i + 1
                while j < n and masked[j] not in ("<", "{", "}", ";"):
                    j += 1
                if j < n and masked[j] in ("<", "{"):
                    seg = masked[i + 1 : j]
                    if "invoke" in seg and seg.strip():
                        end_blank = j
                        # If an unbalanced `(` was opened in JSX text before `{`, extend past matching `)`
                        if masked[j] == "{":
                            close_tag = masked.find("</", j)
                            if close_tag > j:
                                end_blank = close_tag
                        for k in range(i + 1, end_blank):
                            if out[k] != "\n":
                                out[k] = " "
                        i = end_blank
                        continue
        i += 1
    return "".join(out)


# --- Rust blanking scanner ----------------------------------------------------------------------


def mask_rust(text: str, strip_cfg_test: bool = True) -> str:
    """Replaces Rust comments (including nested block comments), strings, raw strings, char
    literals (not lifetimes), and optionally `#[cfg(test)] mod ... { ... }` bodies with spaces.
    Preserves newlines and length 1:1."""
    n = len(text)
    out = list(text)
    i = 0

    def blank_char(idx: int) -> None:
        if out[idx] != "\n":
            out[idx] = " "

    while i < n:
        c = text[i]
        # Line comment
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                blank_char(i)
                i += 1
            continue
        # Nested block comment
        if c == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            blank_char(i)
            blank_char(i + 1)
            i += 2
            while i < n and depth > 0:
                if text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    depth += 1
                    blank_char(i)
                    blank_char(i + 1)
                    i += 2
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    depth -= 1
                    blank_char(i)
                    blank_char(i + 1)
                    i += 2
                else:
                    blank_char(i)
                    i += 1
            continue
        # Raw string r"...", r#"..."#, br#"..."#, cr#"..."#
        if c in ("r", "b", "c") and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            k = i
            if c in ("b", "c") and k + 1 < n and text[k + 1] == "r":
                k += 1
            if text[k] == "r":
                j = k + 1
                hashes = 0
                while j < n and text[j] == "#":
                    hashes += 1
                    j += 1
                if j < n and text[j] == '"':
                    for idx in range(i, j + 1):
                        blank_char(idx)
                    j += 1
                    end_seq = '"' + ("#" * hashes)
                    end_pos = text.find(end_seq, j)
                    stop = (end_pos + len(end_seq)) if end_pos >= 0 else n
                    for idx in range(j, stop):
                        blank_char(idx)
                    i = stop
                    continue
        # Normal / byte string
        if c == '"' or (c in ("b", "c") and i + 1 < n and text[i + 1] == '"' and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_"))):
            start_q = i + 1 if c in ("b", "c") else i
            for idx in range(i, start_q + 1):
                blank_char(idx)
            i = start_q + 1
            while i < n:
                if text[i] == "\\":
                    blank_char(i)
                    if i + 1 < n:
                        blank_char(i + 1)
                    i += 2
                    continue
                if text[i] == '"':
                    blank_char(i)
                    i += 1
                    break
                blank_char(i)
                i += 1
            continue
        # Char literal (distinguish from lifetime `'a`, `'_`, `'static`)
        if c == "'":
            if i + 2 < n and text[i + 1] == "\\":
                # Escaped char literal like `'\n'`, `'\''`, `'\x7f'`, `'\u{1234}'`
                j = i + 2
                while j < n and text[j] != "'" and text[j] != "\n" and j - i <= 12:
                    j += 1
                if j < n and text[j] == "'":
                    for idx in range(i, j + 1):
                        blank_char(idx)
                    i = j + 1
                    continue
            elif i + 2 < n and text[i + 1] != "'" and text[i + 1] != "\n" and text[i + 2] == "'":
                for idx in range(i, i + 3):
                    blank_char(idx)
                i += 3
                continue
        i += 1

    res = "".join(out)
    if strip_cfg_test:
        res = _blank_cfg_test_modules(res)
    return res


def _blank_cfg_test_modules(masked_rust: str) -> str:
    """Blanks `#[cfg(test)] ... mod <name> { ... }` blocks in already-masked Rust."""
    out = list(masked_rust)
    pattern = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")
    for m in pattern.finditer(masked_rust):
        pos = m.end()
        # Skip whitespace and additional attributes before `mod`
        n = len(masked_rust)
        while pos < n:
            while pos < n and masked_rust[pos] in " \t\r\n":
                pos += 1
            if pos < n and masked_rust[pos] == "#":
                bracket = masked_rust.find("[", pos)
                if bracket < 0:
                    break
                end_b = find_matching(masked_rust, bracket, "[", "]")
                if end_b < 0:
                    break
                pos = end_b + 1
                continue
            break
        mod_match = re.match(r"(?:pub(?:\([^)]*\))?\s+)?mod\s+[A-Za-z_]\w*\s*\{", masked_rust[pos:])
        if not mod_match:
            continue
        brace_open = pos + mod_match.end() - 1
        brace_close = find_matching(masked_rust, brace_open, "{", "}")
        stop = brace_close + 1 if brace_close >= 0 else n
        for idx in range(m.start(), stop):
            if out[idx] != "\n":
                out[idx] = " "
    return "".join(out)


# --- Bracket / splitting helpers ----------------------------------------------------------------


def find_matching(text: str, open_pos: int, open_ch: str, close_ch: str) -> int:
    """Finds the matching closing bracket for `open_pos` in already-masked text, or -1."""
    depth = 0
    n = len(text)
    i = open_pos
    while i < n:
        ch = text[i]
        if ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def split_top_level(text: str, masked: str, sep: str = ",") -> list[tuple[int, int]]:
    """Splits `text` (using `masked` for structure) by top-level `sep`, ignoring `=>` and `->`."""
    parts: list[tuple[int, int]] = []
    start = 0
    paren = brace = brack = angle = 0
    n = len(masked)
    i = 0
    while i < n:
        ch = masked[i]
        if ch == "(":
            paren += 1
        elif ch == ")":
            paren = max(0, paren - 1)
        elif ch == "{":
            brace += 1
        elif ch == "}":
            brace = max(0, brace - 1)
        elif ch == "[":
            brack += 1
        elif ch == "]":
            brack = max(0, brack - 1)
        elif ch == "<":
            # Avoid treating `<=` or `<<` as generic bracket; inside types/params `<` opens generic
            if i + 1 < n and masked[i + 1] not in ("=", "<", " "):
                angle += 1
        elif ch == ">":
            prev = masked[i - 1] if i > 0 else ""
            if prev not in ("=", "-") and angle > 0:
                angle -= 1
        elif ch == sep and paren == 0 and brace == 0 and brack == 0 and angle == 0:
            if sep == "?" and (
                (i + 1 < n and masked[i + 1] in (".", "?"))
                or (i > 0 and masked[i - 1] == "?")
            ):
                i += 1
                continue
            parts.append((start, i))
            start = i + 1
        i += 1
    parts.append((start, n))
    return parts


def parse_string_literal(raw: str) -> str | None:
    """Parses a simple JS/TS single- or double-quoted string literal."""
    s = raw.strip()
    if len(s) >= 2 and s[0] == s[-1] and s[0] in ("'", '"'):
        inner = s[1:-1]
        # Reject unescaped quotes of same kind inside (e.g. `'a' + 'b'`)
        i = 0
        while i < len(inner):
            if inner[i] == "\\":
                i += 2
                continue
            if inner[i] == s[0]:
                return None
            i += 1
        return inner
    return None


def snake_to_camel(name: str) -> str:
    """Converts a Rust parameter name to Tauri's lowerCamelCase JS argument key."""
    stripped = name.lstrip("_")
    parts = [p for p in stripped.split("_") if p]
    if not parts:
        return stripped
    return parts[0] + "".join(p[:1].upper() + p[1:] for p in parts[1:])


# --- Rust command parsing -----------------------------------------------------------------------

INJECTED_RUST_TYPES = frozenset(
    {
        "AppHandle",
        "Window",
        "WebviewWindow",
        "Webview",
        "State",
        "Request",
        "CommandScope",
        "GlobalScope",
    }
)


@dataclass
class RustCommandSig:
    name: str
    file: str
    line: int
    required: set[str]
    optional: set[str]

    @property
    def all_keys(self) -> set[str]:
        return self.required | self.optional


def _is_injected_type(type_str: str) -> bool:
    t = type_str.strip()
    # Strip leading lifetime/reference/mut if any
    t = re.sub(r"^&\s*(?:'\w+\s*)?(?:mut\s+)?", "", t)
    # Strip leading `tauri::` / `tauri::ipc::` / `ipc::`
    t = re.sub(r"^(?:tauri::)?(?:ipc::)?", "", t)
    head = re.match(r"([A-Za-z_]\w*)", t)
    return bool(head and head.group(1) in INJECTED_RUST_TYPES)


def _is_option_type(type_str: str) -> bool:
    t = type_str.strip()
    return bool(re.match(r"^(?:(?:std|core)::option::)?Option\s*<", t))


def parse_rust_commands(
    files: dict[str, str],
) -> tuple[dict[str, list[RustCommandSig]], list[str]]:
    """Parses all `#[tauri::command]` / `#[command]` functions from `{rel_path: source}`."""
    commands: dict[str, list[RustCommandSig]] = {}
    problems: list[str] = []
    cmd_attr_re = re.compile(r"#\s*\[\s*(?:tauri::)?command\b")

    for rel_path, source in sorted(files.items()):
        masked = mask_rust(source, strip_cfg_test=True)
        n = len(masked)
        for m in cmd_attr_re.finditer(masked):
            attr_line = line_of(source, m.start())
            open_b = masked.find("[", m.start())
            close_b = find_matching(masked, open_b, "[", "]")
            if close_b < 0:
                problems.append(f"{rel_path}:{attr_line}: unterminated #[tauri::command] attribute")
                continue
            attr_orig = source[open_b : close_b + 1]
            keep_snake = bool(re.search(r'rename_all\s*=\s*"snake_case"', attr_orig))

            # Advance past any further attributes (`#[allow(...)]`, `#[cfg(...)]`, etc.)
            pos = close_b + 1
            while pos < n:
                while pos < n and masked[pos] in " \t\r\n":
                    pos += 1
                if pos < n and masked[pos] == "#":
                    ab = masked.find("[", pos)
                    if ab < 0:
                        break
                    ac = find_matching(masked, ab, "[", "]")
                    if ac < 0:
                        break
                    pos = ac + 1
                    continue
                break

            fn_match = re.match(
                r"(?:pub(?:\s*\([^)]*\))?\s+)?(?:async\s+)?fn\s+([A-Za-z_]\w*)\s*",
                masked[pos:],
            )
            if not fn_match:
                problems.append(
                    f"{rel_path}:{attr_line}: #[tauri::command] not followed by a readable fn signature"
                )
                continue

            fn_name = fn_match.group(1)
            cur = pos + fn_match.end()
            # Optional generics `<...>`
            if cur < n and masked[cur] == "<":
                gen_end = find_matching(masked, cur, "<", ">")
                if gen_end < 0:
                    problems.append(
                        f"{rel_path}:{attr_line}: unterminated generic list on command `{fn_name}`"
                    )
                    continue
                cur = gen_end + 1
            while cur < n and masked[cur] in " \t\r\n":
                cur += 1
            if cur >= n or masked[cur] != "(":
                problems.append(
                    f"{rel_path}:{attr_line}: expected parameter list `(` on command `{fn_name}`"
                )
                continue
            params_end = find_matching(masked, cur, "(", ")")
            if params_end < 0:
                problems.append(
                    f"{rel_path}:{attr_line}: unterminated parameter list on command `{fn_name}`"
                )
                continue

            params_orig = source[cur + 1 : params_end]
            params_mask = masked[cur + 1 : params_end]
            req: set[str] = set()
            opt: set[str] = set()

            for p_start, p_end in split_top_level(params_orig, params_mask, ","):
                seg = params_mask[p_start:p_end].strip()
                if not seg:
                    continue
                # Strip leading attributes on parameter (e.g. `#[allow(...)]`)
                while seg.startswith("#"):
                    ab = seg.find("[")
                    if ab < 0:
                        break
                    ac = find_matching(seg, ab, "[", "]")
                    if ac < 0:
                        break
                    seg = seg[ac + 1 :].lstrip()
                colon = seg.find(":")
                if colon < 0:
                    problems.append(
                        f"{rel_path}:{attr_line}: unreadable parameter `{seg}` on command `{fn_name}`"
                    )
                    continue
                pat = seg[:colon].strip()
                ty = seg[colon + 1 :].strip()
                pat = re.sub(r"^mut\s+", "", pat)
                if pat.startswith("r#"):
                    pat = pat[2:]
                if not re.fullmatch(r"[A-Za-z_]\w*", pat):
                    problems.append(
                        f"{rel_path}:{attr_line}: pattern parameter `{pat}` on command `{fn_name}`"
                    )
                    continue
                if _is_injected_type(ty):
                    continue
                key = pat.lstrip("_") if keep_snake else snake_to_camel(pat)
                if _is_option_type(ty):
                    opt.add(key)
                else:
                    req.add(key)

            commands.setdefault(fn_name, []).append(
                RustCommandSig(
                    name=fn_name,
                    file=rel_path,
                    line=attr_line,
                    required=req,
                    optional=opt,
                )
            )

    return commands, problems


def parse_generate_handlers(
    source: str, rel_path: str
) -> tuple[list[set[str]], list[str]]:
    """Extracts every `generate_handler![...]` list (last path segment per entry) outside tests."""
    masked = mask_rust(source, strip_cfg_test=True)
    lists: list[set[str]] = []
    problems: list[str] = []
    for m in re.finditer(r"\b(?:tauri::)?generate_handler\s*!\s*\[", masked):
        open_b = m.end() - 1
        close_b = find_matching(masked, open_b, "[", "]")
        if close_b < 0:
            problems.append(
                f"{rel_path}:{line_of(source, m.start())}: unterminated generate_handler!["
            )
            continue
        body = masked[open_b + 1 : close_b]
        names: set[str] = set()
        for raw_entry in body.split(","):
            entry = raw_entry.strip()
            if not entry:
                continue
            # Drop optional `#[cfg(...)]` attributes on individual handler entries
            entry = re.sub(r"#\s*\[[^\]]*\]\s*", "", entry).strip()
            if not entry:
                continue
            seg = entry.split("::")[-1].strip()
            if re.fullmatch(r"[A-Za-z_]\w*", seg):
                names.add(seg)
            else:
                problems.append(
                    f"{rel_path}:{line_of(source, m.start())}: unreadable generate_handler! entry `{entry}`"
                )
        lists.append(names)
    return lists, problems


def parse_android_command_names(source: str, rel_path: str) -> tuple[set[str], list[str]]:
    """Extracts string entries from `pub const COMMANDS: &[&str] = &[...];`."""
    problems: list[str] = []
    m = re.search(r"\bCOMMANDS\b[^=]*=\s*&?\s*\[", source)
    if not m:
        return set(), [f"{rel_path}:1: COMMANDS constant not found"]
    open_b = m.end() - 1
    close_b = find_matching(source, open_b, "[", "]")
    if close_b < 0:
        return set(), [f"{rel_path}:{line_of(source, m.start())}: unterminated COMMANDS list"]
    body = source[open_b + 1 : close_b]
    return set(re.findall(r'"([A-Za-z0-9_]+)"', body)), problems


def parse_android_default_permissions(source: str) -> set[str]:
    """Extracts command names allowed by `allow-<kebab-case>` entries in default.toml."""
    allowed: set[str] = set()
    for name in re.findall(r'"allow-([a-z0-9-]+)"', source):
        allowed.add(name.replace("-", "_"))
    return allowed


# --- TypeScript constants, types, invoke() call sites, and brulion:* events ---------------------


def collect_ts_string_constants(
    files: dict[str, str], masked_files: dict[str, str]
) -> dict[str, str]:
    """Collects `const NAME = '...'` constants that have a single consistent string literal value."""
    candidates: dict[str, set[str]] = {}
    const_re = re.compile(r"\bconst\s+([A-Za-z_$][\w$]*)\s*(?::\s*string\s*)?=")
    for rel_path, source in files.items():
        masked = masked_files[rel_path]
        n = len(source)
        for m in const_re.finditer(masked):
            name = m.group(1)
            pos = m.end()
            while pos < n and source[pos] in " \t\r\n":
                pos += 1
            if pos >= n or source[pos] not in ("'", '"'):
                continue
            quote = source[pos]
            j = pos + 1
            while j < n:
                if source[j] == "\\":
                    j += 2
                    continue
                if source[j] == quote:
                    break
                if source[j] == "\n":
                    j = n
                    break
                j += 1
            if j < n and source[j] == quote:
                val = source[pos + 1 : j]
                tail = masked[j + 1 : j + 10].lstrip()
                if tail.startswith("+"):
                    continue
                candidates.setdefault(name, set()).add(val)
    return {k: next(iter(v)) for k, v in candidates.items() if len(v) == 1}


def collect_ts_named_types(
    files: dict[str, str], masked_files: dict[str, str]
) -> dict[str, tuple[set[str], set[str]]]:
    """Collects `{ req, opt }` property keys of top-level `interface Name { ... }` and
    `type Name = { ... }` declarations."""
    types: dict[str, tuple[set[str], set[str]]] = {}
    decl_re = re.compile(r"\b(?:interface\s+([A-Za-z_$][\w$]*)\s*(?:extends\s+[^{]+)?|type\s+([A-Za-z_$][\w$]*)\s*=\s*)\{")
    for rel_path, source in files.items():
        masked = masked_files[rel_path]
        for m in decl_re.finditer(masked):
            name = m.group(1) or m.group(2)
            open_b = m.end() - 1
            close_b = find_matching(masked, open_b, "{", "}")
            if close_b < 0:
                continue
            req, opt = parse_type_literal_keys(source[open_b + 1 : close_b], masked[open_b + 1 : close_b])
            types[name] = (req, opt)
    return types


def parse_type_literal_keys(body_orig: str, body_masked: str) -> tuple[set[str], set[str]]:
    """Extracts `(required, optional)` property keys from a TS `{ a: T; b?: U }` type body."""
    req: set[str] = set()
    opt: set[str] = set()
    # Split by top-level `;` or `,` or newline boundaries
    paren = brace = brack = angle = 0
    start = 0
    segments: list[tuple[int, int]] = []
    n = len(body_masked)
    for i, ch in enumerate(body_masked):
        if ch == "(":
            paren += 1
        elif ch == ")":
            paren = max(0, paren - 1)
        elif ch == "{":
            brace += 1
        elif ch == "}":
            brace = max(0, brace - 1)
        elif ch == "[":
            brack += 1
        elif ch == "]":
            brack = max(0, brack - 1)
        elif ch == "<":
            angle += 1
        elif ch == ">":
            prev = body_masked[i - 1] if i > 0 else ""
            if prev not in ("=", "-") and angle > 0:
                angle -= 1
        elif ch in (";", ",", "\n") and paren == 0 and brace == 0 and brack == 0 and angle == 0:
            segments.append((start, i))
            start = i + 1
    segments.append((start, n))

    for s, e in segments:
        seg = body_orig[s:e].strip()
        seg_m = body_masked[s:e].strip()
        if not seg_m or seg_m.startswith("["):
            continue
        m = re.match(r"^(?:readonly\s+)?(?:((?:[^\W\d]|[$_])[\w$]*)|'([^']+)'|\"([^\"]+)\")\s*(\?)?\s*:", seg)
        if not m:
            continue
        key = m.group(1) or m.group(2) or m.group(3)
        if m.group(4):
            opt.add(key)
        else:
            req.add(key)
    return req, opt


def resolve_ts_string_expr(
    expr_orig: str, expr_masked: str, constants: dict[str, str]
) -> str | None:
    """Resolves a string literal, single-valued constant identifier, or template with constants."""
    s = expr_orig.strip()
    lit = parse_string_literal(s)
    if lit is not None:
        return lit
    if re.fullmatch(r"[A-Za-z_$][\w$]*", s) and s in constants:
        return constants[s]
    if len(s) >= 2 and s[0] == "`" and s[-1] == "`":
        inner = s[1:-1]
        out: list[str] = []
        i = 0
        while i < len(inner):
            if inner[i] == "\\":
                if i + 1 < len(inner):
                    out.append(inner[i + 1])
                i += 2
                continue
            if inner[i] == "$" and i + 1 < len(inner) and inner[i + 1] == "{":
                close = inner.find("}", i + 2)
                if close < 0:
                    return None
                var = inner[i + 2 : close].strip()
                if var in constants:
                    out.append(constants[var])
                else:
                    return None
                i = close + 1
                continue
            out.append(inner[i])
            i += 1
        return "".join(out)
    return None


def _parse_object_literal_keys(
    obj_orig: str,
    obj_masked: str,
    source: str,
    masked: str,
    call_pos: int,
    named_types: dict[str, tuple[set[str], set[str]]],
) -> tuple[set[str], set[str]] | None:
    """Extracts `(required, optional)` keys from `{ ... }`, or `None` if dynamic."""
    s_orig = obj_orig.strip()
    s_mask = obj_masked.strip()
    if not (s_mask.startswith("{") and s_mask.endswith("}")):
        return None
    inner_orig = s_orig[1:-1]
    inner_mask = s_mask[1:-1]
    req: set[str] = set()
    opt: set[str] = set()

    for p_start, p_end in split_top_level(inner_orig, inner_mask, ","):
        entry_orig = inner_orig[p_start:p_end].strip()
        entry_mask = inner_mask[p_start:p_end].strip()
        if not entry_mask:
            continue
        if entry_mask.startswith("..."):
            spread_orig = entry_orig[3:].strip()
            spread_mask = entry_mask[3:].strip()
            # Unwrap outer parens `...(cond ? { a } : {})`
            while spread_mask.startswith("(") and spread_mask.endswith(")") and find_matching(spread_mask, 0, "(", ")") == len(spread_mask) - 1:
                spread_orig = spread_orig[1:-1].strip()
                spread_mask = spread_mask[1:-1].strip()
            # Conditional spread `cond ? { a } : {}`
            q_parts = split_top_level(spread_orig, spread_mask, "?")
            if len(q_parts) == 2:
                rest_o = spread_orig[q_parts[1][0] :]
                rest_m = spread_mask[q_parts[1][0] :]
                c_parts = split_top_level(rest_o, rest_m, ":")
                if len(c_parts) == 2:
                    b1_o, b1_m = rest_o[c_parts[0][0] : c_parts[0][1]].strip(), rest_m[c_parts[0][0] : c_parts[0][1]].strip()
                    b2_o, b2_m = rest_o[c_parts[1][0] : c_parts[1][1]].strip(), rest_m[c_parts[1][0] : c_parts[1][1]].strip()
                    k1 = _parse_object_literal_keys(b1_o, b1_m, source, masked, call_pos, named_types)
                    k2 = _parse_object_literal_keys(b2_o, b2_m, source, masked, call_pos, named_types)
                    if k1 is not None and k2 is not None:
                        opt |= k1[0] | k1[1] | k2[0] | k2[1]
                        continue
            # Spread of a typed identifier `...args`
            if re.fullmatch(r"[A-Za-z_$][\w$]*", spread_mask):
                resolved = _resolve_ident_arg_keys(spread_mask, source, masked, call_pos, named_types)
                if resolved is not None:
                    opt |= resolved[0] | resolved[1]
                    continue
            return None

        # Computed key `[expr]: val` -> dynamic
        if entry_mask.startswith("["):
            return None

        # `key: val` or `'quoted': val` or `method(...)`
        colon_parts = split_top_level(entry_orig, entry_mask, ":")
        if len(colon_parts) >= 2:
            key_raw = entry_orig[colon_parts[0][0] : colon_parts[0][1]].strip()
            lit = parse_string_literal(key_raw)
            if lit is not None:
                req.add(lit)
                continue
            if re.fullmatch(r"(?:[^\W\d]|[$_])[\w$]*", key_raw):
                req.add(key_raw)
                continue
            return None

        # Method shorthand `foo(...) { ... }`
        method_m = re.match(r"^(?:async\s+)?((?:[^\W\d]|[$_])[\w$]*)\s*\(", entry_mask)
        if method_m:
            req.add(method_m.group(1))
            continue

        # Property shorthand `{ foo }`
        if re.fullmatch(r"(?:[^\W\d]|[$_])[\w$]*", entry_mask):
            req.add(entry_mask)
            continue

        return None

    return req, opt


def _resolve_type_expr_keys(
    type_orig: str,
    type_masked: str,
    named_types: dict[str, tuple[set[str], set[str]]],
) -> tuple[set[str], set[str]] | None:
    t_orig = type_orig.strip()
    t_mask = type_masked.strip()
    if t_mask.startswith("{") and t_mask.endswith("}"):
        return parse_type_literal_keys(t_orig[1:-1], t_mask[1:-1])
    # Strip trailing `| undefined` or `| null`
    base_m = re.match(r"^([A-Za-z_$][\w$]*)\b", t_mask)
    if base_m:
        name = base_m.group(1)
        if name == "Record":
            return None
        if name in named_types:
            return (set(named_types[name][0]), set(named_types[name][1]))
    return None


def _resolve_ident_arg_keys(
    ident: str,
    source: str,
    masked: str,
    call_pos: int,
    named_types: dict[str, tuple[set[str], set[str]]],
) -> tuple[set[str], set[str]] | None:
    """Looks up the nearest declaration of `ident` above `call_pos` in the same file."""
    prefix_orig = source[:call_pos]
    prefix_mask = masked[:call_pos]

    # Find nearest `const/let/var <ident>` or parameter `<ident>:` above call_pos
    decl_matches = list(
        re.finditer(
            rf"(?:\b(?:const|let|var)\s+{re.escape(ident)}\b|[(,\n]\s*{re.escape(ident)}\s*\??\s*:)",
            prefix_mask,
        )
    )
    if not decl_matches:
        return None
    m = decl_matches[-1]
    decl_start = m.start()

    # Check if it's a variable declaration `const/let/var ident ... = ...`
    var_m = re.match(
        rf"\b(?:const|let|var)\s+{re.escape(ident)}\b",
        prefix_mask[decl_start:],
    )
    if var_m:
        pos = decl_start + var_m.end()
        n = len(prefix_mask)
        while pos < n and prefix_mask[pos] in " \t\r\n":
            pos += 1
        # Optional type annotation `: Type`
        if pos < n and prefix_mask[pos] == ":":
            ty_start = pos + 1
            # Scan to top-level `=` or `;`
            paren = brace = brack = angle = 0
            k = ty_start
            while k < n:
                ch = prefix_mask[k]
                if ch == "(":
                    paren += 1
                elif ch == ")":
                    paren = max(0, paren - 1)
                elif ch == "{":
                    brace += 1
                elif ch == "}":
                    brace = max(0, brace - 1)
                elif ch == "[":
                    brack += 1
                elif ch == "]":
                    brack = max(0, brack - 1)
                elif ch == "<":
                    angle += 1
                elif ch == ">":
                    prev = prefix_mask[k - 1] if k > 0 else ""
                    if prev not in ("=", "-") and angle > 0:
                        angle -= 1
                elif ch in ("=", ";") and paren == 0 and brace == 0 and brack == 0 and angle == 0:
                    # Ensure `=` is not `=>`
                    if ch == "=" and k + 1 < n and prefix_mask[k + 1] == ">":
                        k += 2
                        continue
                    break
                k += 1
            resolved_ty = _resolve_type_expr_keys(
                prefix_orig[ty_start:k], prefix_mask[ty_start:k], named_types
            )
            if resolved_ty is not None:
                return resolved_ty
            pos = k

        while pos < n and prefix_mask[pos] in " \t\r\n":
            pos += 1
        if pos >= n or prefix_mask[pos] != "=":
            return None
        init_start = pos + 1
        # Scan to top-level `;`
        paren = brace = brack = 0
        k = init_start
        while k < n:
            ch = prefix_mask[k]
            if ch == "(":
                paren += 1
            elif ch == ")":
                paren = max(0, paren - 1)
            elif ch == "{":
                brace += 1
            elif ch == "}":
                brace = max(0, brace - 1)
            elif ch == "[":
                brack += 1
            elif ch == "]":
                brack = max(0, brack - 1)
            elif ch == ";" and paren == 0 and brace == 0 and brack == 0:
                break
            k += 1
        init_orig = prefix_orig[init_start:k].strip()
        init_mask = prefix_mask[init_start:k].strip()

        req: set[str] = set()
        opt: set[str] = set()
        # Check object literal initializer or conditional of object literals
        parsed_init = _parse_arg_expr_keys(
            init_orig, init_mask, source, masked, decl_start, named_types
        )
        if parsed_init is None:
            return None
        req |= parsed_init[0]
        opt |= parsed_init[1]

        # Collect any subsequent `ident.key =` assignments between declaration and call_pos
        between_mask = prefix_mask[k:call_pos]
        for am in re.finditer(rf"\b{re.escape(ident)}\.([A-Za-z_$][\w$]*)\s*=(?!=)", between_mask):
            opt.add(am.group(1))
        return req, opt

    # Otherwise: function parameter `ident?: Type`
    colon_pos = prefix_mask.find(":", decl_start)
    if colon_pos < 0:
        return None
    ty_start = colon_pos + 1
    paren = brace = brack = angle = 0
    k = ty_start
    n = len(prefix_mask)
    while k < n:
        ch = prefix_mask[k]
        if ch == "(":
            paren += 1
        elif ch == ")":
            if paren == 0 and brace == 0 and brack == 0 and angle == 0:
                break
            paren -= 1
        elif ch == "{":
            brace += 1
        elif ch == "}":
            brace = max(0, brace - 1)
        elif ch == "[":
            brack += 1
        elif ch == "]":
            brack = max(0, brack - 1)
        elif ch == "<":
            angle += 1
        elif ch == ">":
            prev = prefix_mask[k - 1] if k > 0 else ""
            if prev not in ("=", "-") and angle > 0:
                angle -= 1
        elif ch in (",", "=") and paren == 0 and brace == 0 and brack == 0 and angle == 0:
            if ch == "=" and k + 1 < n and prefix_mask[k + 1] == ">":
                k += 2
                continue
            break
        k += 1
    return _resolve_type_expr_keys(prefix_orig[ty_start:k], prefix_mask[ty_start:k], named_types)


def _parse_arg_expr_keys(
    arg_orig: str,
    arg_masked: str,
    source: str,
    masked: str,
    call_pos: int,
    named_types: dict[str, tuple[set[str], set[str]]],
) -> tuple[set[str], set[str]] | None:
    s_orig = arg_orig.strip()
    s_mask = arg_masked.strip()
    if not s_mask or s_mask == "undefined":
        return set(), set()

    # Unwrap outer parens
    while s_mask.startswith("(") and s_mask.endswith(")") and find_matching(s_mask, 0, "(", ")") == len(s_mask) - 1:
        s_orig = s_orig[1:-1].strip()
        s_mask = s_mask[1:-1].strip()

    # Strip trailing `as ...` type assertion
    as_m = re.search(r"\s+as\s+[A-Za-z_$][\w$.<>|&\s{}\[\]:;?]*$", s_mask)
    if as_m and s_mask[: as_m.start()].strip().endswith("}"):
        s_orig = s_orig[: as_m.start()].strip()
        s_mask = s_mask[: as_m.start()].strip()

    # Object literal
    if s_mask.startswith("{") and s_mask.endswith("}"):
        return _parse_object_literal_keys(s_orig, s_mask, source, masked, call_pos, named_types)

    # Conditional `cond ? a : b`
    q_parts = split_top_level(s_orig, s_mask, "?")
    if len(q_parts) == 2:
        rest_o = s_orig[q_parts[1][0] :]
        rest_m = s_mask[q_parts[1][0] :]
        c_parts = split_top_level(rest_o, rest_m, ":")
        if len(c_parts) == 2:
            b1 = _parse_arg_expr_keys(
                rest_o[c_parts[0][0] : c_parts[0][1]],
                rest_m[c_parts[0][0] : c_parts[0][1]],
                source,
                masked,
                call_pos,
                named_types,
            )
            b2 = _parse_arg_expr_keys(
                rest_o[c_parts[1][0] : c_parts[1][1]],
                rest_m[c_parts[1][0] : c_parts[1][1]],
                source,
                masked,
                call_pos,
                named_types,
            )
            if b1 is not None and b2 is not None:
                return set(), (b1[0] | b1[1] | b2[0] | b2[1])
        return None

    # Identifier
    if re.fullmatch(r"[A-Za-z_$][\w$]*", s_mask):
        return _resolve_ident_arg_keys(s_mask, source, masked, call_pos, named_types)

    return None


@dataclass
class InvokeSite:
    file: str
    line: int
    raw_name: str | None  # None => dynamic command
    plugin: str | None  # None => app command, else plugin name
    command: str | None  # None => dynamic command
    dynamic_helper: str | None  # enclosing function name if dynamic
    arg_keys: tuple[set[str], set[str]] | None  # None => dynamic arguments


def _enclosing_function_name(masked: str, pos: int) -> str | None:
    prefix = masked[:pos]
    matches = list(
        re.finditer(
            r"(?:\bfunction\s+([A-Za-z_$][\w$]*)\s*(?:<[^>]*>\s*)?\(|\bconst\s+([A-Za-z_$][\w$]*)\s*=\s*(?:async\s*)?\()",
            prefix,
        )
    )
    if not matches:
        return None
    last = matches[-1]
    return last.group(1) or last.group(2)


def _skip_optional_type_args(masked: str, pos: int) -> tuple[int, bool]:
    """From right after `invoke`, skips whitespace and optional `<...>` type arguments.
    Returns `(pos_of_open_paren_or_next, is_call)`. A `;` ends the attempt only outside brackets."""
    n = len(masked)
    i = pos
    while i < n and masked[i] in " \t\r\n":
        i += 1
    if i < n and masked[i] == "(":
        return i, True
    if i >= n or masked[i] != "<":
        return i, False

    angle = 0
    paren = brace = brack = 0
    j = i
    while j < n:
        ch = masked[j]
        if ch == "<":
            angle += 1
        elif ch == ">":
            prev = masked[j - 1] if j > 0 else ""
            if prev == "=":
                # `=>` arrow type inside generic arguments
                j += 1
                continue
            angle -= 1
            if angle == 0:
                k = j + 1
                while k < n and masked[k] in " \t\r\n":
                    k += 1
                if k < n and masked[k] == "(":
                    return k, True
                return i, False
        elif ch == "(":
            paren += 1
        elif ch == ")":
            paren = max(0, paren - 1)
        elif ch == "{":
            brace += 1
        elif ch == "}":
            brace = max(0, brace - 1)
        elif ch == "[":
            brack += 1
        elif ch == "]":
            brack = max(0, brack - 1)
        elif ch == ";" and angle == 0 and paren == 0 and brace == 0 and brack == 0:
            return i, False
        j += 1
    return i, False


def _invoke_import_aliases(masked: str) -> list[str]:
    """The names X of `import { invoke as X } from …`: a call of X is an `invoke` call."""
    return [
        name
        for clause in re.findall(r"\bimport\s*\{([^{}]*)\}\s*from\b", masked)
        for name in re.findall(r"(?<![\w$.])invoke\s+as\s+([A-Za-z_$][\w$]*)", clause)
    ]


def _is_non_call_invoke_token(masked: str, start: int, end: int) -> bool:
    """Recognizes `import { invoke }`, `invoke as X` (see `_invoke_import_aliases`), `typeof invoke`, `invoke:` property, `function invoke`,
    `const invoke =`, or bare reference not followed by `(` or `<...>`."""
    line_start = masked.rfind("\n", 0, start) + 1
    before = masked[line_start:start]
    if re.search(r"\bimport\b", before) or re.search(r"\bexport\b", before):
        return True
    renamed = re.match(r"\s+as\s+([A-Za-z_$][\w$]*)", masked[end:])
    if renamed and renamed.group(1) in _invoke_import_aliases(masked):
        return True
    if re.search(r"\b(?:typeof|function|const|let|var)\s+$", before):
        return True
    after = masked[end : end + 20].lstrip()
    if after.startswith(":"):
        return True
    # Bare reference (e.g. `if (typeof invoke !== 'function')`, `return invoke;`, `invoke,`)
    if not after or after[0] in (",", ")", "}", ";", "!", "=", "&", "|", "?", ".", "["):
        return True
    return False


def scan_invoke_sites(
    files: dict[str, str],
    masked_files: dict[str, str],
    constants: dict[str, str],
    named_types: dict[str, tuple[set[str], set[str]]],
) -> tuple[list[InvokeSite], int, list[str]]:
    """Scans all `invoke` tokens across `files`, also under the name an import gives it. Returns
    `(sites, non_call_count, problems)`. A file's own `const invoke = …` that passes all its
    arguments on (`X(...args)`) names no command: the calls of that `invoke` are read."""
    sites: list[InvokeSite] = []
    non_calls = 0
    problems: list[str] = []

    for rel_path, source in sorted(files.items()):
        masked = masked_files[rel_path]
        aliases = _invoke_import_aliases(masked)
        names = "|".join(re.escape(name) for name in ("invoke", "invokeTyped", *aliases))
        token_re = re.compile(rf"(?<![\w$.])(?:{names})(?![\w$])")
        wraps = bool(aliases) and re.search(r"\b(?:const|function)\s+invoke\b", masked) is not None
        for m in token_re.finditer(masked):
            ln = line_of(source, m.start())
            line_start = masked.rfind("\n", 0, m.start()) + 1
            if re.search(r"\bfunction\s+$", masked[line_start : m.start()]):
                non_calls += 1
                continue
            open_p, is_call = _skip_optional_type_args(masked, m.end())
            if not is_call:
                if _is_non_call_invoke_token(masked, m.start(), m.end()):
                    non_calls += 1
                else:
                    problems.append(
                        f"{rel_path}:{ln}: unrecognized `{m.group(0)}` token (neither call nor known reference)"
                    )
                continue

            close_p = find_matching(masked, open_p, "(", ")")
            if close_p < 0:
                problems.append(f"{rel_path}:{ln}: unterminated `{m.group(0)}(` call")
                continue

            args_orig = source[open_p + 1 : close_p]
            args_mask = masked[open_p + 1 : close_p]
            if (
                wraps
                and m.group(0) in aliases
                and re.fullmatch(r"\s*\.\.\.[A-Za-z_$][\w$]*\s*", args_mask)
            ):
                non_calls += 1
                continue
            if (
                m.group(0) == "invoke"
                and _enclosing_function_name(masked, m.start()) == "invokeTyped"
                and re.match(r"\s*cmd\s*,\s*call\s*\[\s*0\s*\](?:\s+as\b|\s*$)", args_mask)
            ):
                non_calls += 1
                continue
            arg_spans = split_top_level(args_orig, args_mask, ",")
            if not arg_spans or not args_orig[arg_spans[0][0] : arg_spans[0][1]].strip():
                problems.append(f"{rel_path}:{ln}: `invoke()` called with no command argument")
                continue

            a0_s, a0_e = arg_spans[0]
            raw_name = resolve_ts_string_expr(args_orig[a0_s:a0_e], args_mask[a0_s:a0_e], constants)
            plugin: str | None = None
            command: str | None = None
            helper: str | None = None
            if raw_name is not None:
                if raw_name.startswith("plugin:") and "|" in raw_name:
                    p_part, c_part = raw_name[len("plugin:") :].split("|", 1)
                    plugin = p_part
                    command = c_part
                else:
                    command = raw_name
            else:
                helper = _enclosing_function_name(masked, m.start())

            if len(arg_spans) >= 2:
                a1_s, a1_e = arg_spans[1]
                arg_keys = _parse_arg_expr_keys(
                    args_orig[a1_s:a1_e],
                    args_mask[a1_s:a1_e],
                    source,
                    masked,
                    m.start(),
                    named_types,
                )
            else:
                arg_keys = (set(), set())

            sites.append(
                InvokeSite(
                    file=rel_path,
                    line=ln,
                    raw_name=raw_name,
                    plugin=plugin,
                    command=command,
                    dynamic_helper=helper,
                    arg_keys=arg_keys,
                )
            )

    return sites, non_calls, problems


def extract_dynamic_helper_calls(
    source: str, masked: str, helper_name: str, rel_path: str
) -> tuple[list[tuple[int, str]], list[str]]:
    """Finds every call `helper_name('literal')` in `source` (excluding its declaration)."""
    found: list[tuple[int, str]] = []
    problems: list[str] = []
    call_re = re.compile(rf"(?<![\w$.]){re.escape(helper_name)}\s*\(")
    for m in call_re.finditer(masked):
        before = masked[max(0, m.start() - 20) : m.start()]
        if re.search(r"\bfunction\s+$", before):
            continue
        open_p = m.end() - 1
        close_p = find_matching(masked, open_p, "(", ")")
        ln = line_of(source, m.start())
        if close_p < 0:
            problems.append(f"{rel_path}:{ln}: unterminated `{helper_name}(` call")
            continue
        arg_orig = source[open_p + 1 : close_p].strip()
        lit = parse_string_literal(arg_orig)
        if lit is None:
            problems.append(
                f"{rel_path}:{ln}: `{helper_name}()` called with non-literal argument `{arg_orig}`"
            )
            continue
        found.append((ln, lit))
    return found, problems


# --- Window event scanning ----------------------------------------------------------------------


def strip_pair(orig: str, masked: str) -> tuple[str, str]:
    """Strips leading/trailing whitespace using `orig`'s bounds so `orig` and `masked` stay 1:1 aligned."""
    start = 0
    end = len(orig)
    while start < end and orig[start] in " \t\r\n":
        start += 1
    while end > start and orig[end - 1] in " \t\r\n":
        end -= 1
    return orig[start:end], masked[start:end]


def _resolve_event_names(
    expr_orig: str, expr_masked: str, constants: dict[str, str]
) -> list[str] | None:
    """Resolves a string literal, constant, or conditional of literals/constants."""
    s_o, s_m = strip_pair(expr_orig, expr_masked)
    while s_m.startswith("(") and s_m.endswith(")") and find_matching(s_m, 0, "(", ")") == len(s_m) - 1:
        s_o, s_m = strip_pair(s_o[1:-1], s_m[1:-1])
    single = resolve_ts_string_expr(s_o, s_m, constants)
    if single is not None:
        return [single]
    q_parts = split_top_level(s_o, s_m, "?")
    if len(q_parts) == 2:
        rest_o = s_o[q_parts[1][0] :]
        rest_m = s_m[q_parts[1][0] :]
        c_parts = split_top_level(rest_o, rest_m, ":")
        if len(c_parts) == 2:
            b1 = _resolve_event_names(
                rest_o[c_parts[0][0] : c_parts[0][1]],
                rest_m[c_parts[0][0] : c_parts[0][1]],
                constants,
            )
            b2 = _resolve_event_names(
                rest_o[c_parts[1][0] : c_parts[1][1]],
                rest_m[c_parts[1][0] : c_parts[1][1]],
                constants,
            )
            if b1 is not None and b2 is not None:
                return b1 + b2
    return None


def scan_web_events(
    files: dict[str, str],
    masked_files: dict[str, str],
    constants: dict[str, str],
) -> tuple[dict[str, list[str]], dict[str, list[str]], set[str], list[str]]:
    """Returns `(dispatched, listened, dynamic_files_seen, problems)` for `brulion:*` events."""
    dispatched: dict[str, list[str]] = {}
    listened: dict[str, list[str]] = {}
    dynamic_files: set[str] = set()
    problems: list[str] = []

    dispatch_re = re.compile(r"\bnew\s+(?:CustomEvent|Event)\s*(?:<[^>]*>\s*)?\(")
    listen_re = re.compile(r"\baddEventListener\s*\(")

    def handle_match(
        rel_path: str, source: str, masked: str, m: re.Match[str], target: dict[str, list[str]]
    ) -> None:
        open_p = m.end() - 1
        close_p = find_matching(masked, open_p, "(", ")")
        ln = line_of(source, m.start())
        if close_p < 0:
            problems.append(f"{rel_path}:{ln}: unterminated event call")
            return
        args_o = source[open_p + 1 : close_p]
        args_m = masked[open_p + 1 : close_p]
        spans = split_top_level(args_o, args_m, ",")
        if not spans:
            return
        a0_s, a0_e = spans[0]
        names = _resolve_event_names(args_o[a0_s:a0_e], args_m[a0_s:a0_e], constants)
        if names is None:
            dynamic_files.add(rel_path)
            return
        for name in names:
            if name.startswith("brulion:") and not name.startswith("brulion://"):
                target.setdefault(name, []).append(f"{rel_path}:{ln}")

    for rel_path, source in sorted(files.items()):
        masked = masked_files[rel_path]
        for m in dispatch_re.finditer(masked):
            handle_match(rel_path, source, masked, m, dispatched)
        for m in listen_re.finditer(masked):
            handle_match(rel_path, source, masked, m, listened)

    return dispatched, listened, dynamic_files, problems


def scan_native_event_dispatchers(
    kt_files: dict[str, str], rs_files: dict[str, str]
) -> dict[str, list[str]]:
    """Finds `CustomEvent('brulion:...'` / `Event('brulion:...'` in non-test Kotlin/Rust files."""
    found: dict[str, list[str]] = {}
    ev_re = re.compile(r"""(?:CustomEvent|Event)\(\s*['"](brulion:(?!//)[^'"\\]+)['"]""")

    for rel_path, source in sorted(kt_files.items()):
        for m in ev_re.finditer(source):
            found.setdefault(m.group(1), []).append(f"{rel_path}:{line_of(source, m.start())}")

    for rel_path, source in sorted(rs_files.items()):
        # Strip `#[cfg(test)] mod ...` before scanning raw strings for native dispatches
        masked_only_tests = _blank_cfg_test_modules(source)
        for m in ev_re.finditer(masked_only_tests):
            found.setdefault(m.group(1), []).append(f"{rel_path}:{line_of(source, m.start())}")

    return found


# --- Pure end-to-end checker --------------------------------------------------------------------


@dataclass
class ParitySummary:
    app_commands_registered: int
    android_commands_registered: int
    invoke_sites_read: int
    non_call_invoke_tokens: int
    uninvoked_app_commands: list[str]
    uninvoked_android_commands: list[str]
    web_dispatched_events: int
    web_listened_events: int
    native_dispatched_events: int


def check_parity(
    web_files: dict[str, str],
    tauri_rs_files: dict[str, str],
    tauri_lib_rs_path: str,
    android_rs_files: dict[str, str],
    android_lib_rs_path: str,
    android_command_names_path: str,
    android_default_toml: str,
    capabilities_files: dict[str, str],
    native_kt_files: dict[str, str],
    *,
    dynamic_commands: dict[tuple[str, str], str] = DYNAMIC_COMMANDS,
    third_party_commands: dict[str, dict[str, tuple[set[str], set[str]]]] = THIRD_PARTY_COMMANDS,
    dynamic_arguments: dict[tuple[str, str], str] = DYNAMIC_ARGUMENTS,
    dynamic_event_sites: dict[str, str] = DYNAMIC_EVENT_SITES,
    events_without_listener: dict[str, str] = EVENTS_WITHOUT_LISTENER,
    events_without_dispatcher: dict[str, str] = EVENTS_WITHOUT_DISPATCHER,
) -> tuple[list[str], ParitySummary]:
    problems: list[str] = []

    # 1. Mask each TS file once
    masked_web: dict[str, str] = {}
    for rel_path, src in web_files.items():
        m = mask_ts(src)
        if rel_path.endswith(".tsx"):
            m = mask_jsx_text(src, m)
        masked_web[rel_path] = m

    constants = collect_ts_string_constants(web_files, masked_web)
    named_types = collect_ts_named_types(web_files, masked_web)

    # 2. Parse Rust commands & registrations
    app_cmds, app_cmd_probs = parse_rust_commands(tauri_rs_files)
    problems.extend(app_cmd_probs)

    app_handler_lists, app_h_probs = parse_generate_handlers(
        tauri_rs_files.get(tauri_lib_rs_path, ""), tauri_lib_rs_path
    )
    problems.extend(app_h_probs)
    app_registered: set[str] = set().union(*app_handler_lists) if app_handler_lists else set()

    for name in sorted(app_registered):
        sigs = app_cmds.get(name, [])
        if len(sigs) == 0:
            problems.append(
                f"{tauri_lib_rs_path}: registered command `{name}` has no parsed #[tauri::command]"
            )
        elif len(sigs) > 1:
            base = (sigs[0].required, sigs[0].optional)
            for other in sigs[1:]:
                if (other.required, other.optional) != base:
                    problems.append(
                        f"{other.file}:{other.line}: cfg variants of `{name}` disagree on keys"
                    )

    android_cmds, android_cmd_probs = parse_rust_commands(android_rs_files)
    problems.extend(android_cmd_probs)

    android_handler_lists, android_h_probs = parse_generate_handlers(
        android_rs_files.get(android_lib_rs_path, ""), android_lib_rs_path
    )
    problems.extend(android_h_probs)
    android_registered: set[str] = (
        set().union(*android_handler_lists) if android_handler_lists else set()
    )
    android_const_cmds, android_c_probs = parse_android_command_names(
        android_rs_files.get(android_command_names_path, ""), android_command_names_path
    )
    problems.extend(android_c_probs)
    android_allowed_perms = parse_android_default_permissions(android_default_toml)

    for name in sorted(android_registered):
        sigs = android_cmds.get(name, [])
        if len(sigs) == 0:
            problems.append(
                f"{android_lib_rs_path}: registered plugin command `{name}` has no parsed #[tauri::command]"
            )
        elif len(sigs) > 1:
            base = (sigs[0].required, sigs[0].optional)
            for other in sigs[1:]:
                if (other.required, other.optional) != base:
                    problems.append(
                        f"{other.file}:{other.line}: cfg variants of plugin command `{name}` disagree on keys"
                    )

    # 3. Scan TS invoke sites
    sites, non_calls, scan_probs = scan_invoke_sites(web_files, masked_web, constants, named_types)
    problems.extend(scan_probs)

    used_dynamic_cmds: set[tuple[str, str]] = set()
    used_dynamic_args: set[tuple[str, str]] = set()
    invoked_app_names: set[str] = set()
    invoked_android_names: set[str] = set()

    lib_rs_masked = mask_rust(tauri_rs_files.get(tauri_lib_rs_path, ""), strip_cfg_test=True)
    cap_permissions: set[str] = set()
    for cap_src in capabilities_files.values():
        try:
            parsed_cap = json.loads(cap_src)
            for perm in parsed_cap.get("permissions", []):
                if isinstance(perm, str):
                    cap_permissions.add(perm)
                elif isinstance(perm, dict) and isinstance(perm.get("identifier"), str):
                    cap_permissions.add(perm["identifier"])
        except json.JSONDecodeError:
            pass

    def check_keys(
        loc: str,
        label: str,
        site_keys: tuple[set[str], set[str]] | None,
        sigs: list[RustCommandSig],
    ) -> None:
        if site_keys is None:
            key_pair = (loc.split(":", 1)[0], label)
            if key_pair in dynamic_arguments:
                used_dynamic_args.add(key_pair)
            else:
                problems.append(f"{loc}: dynamic arguments for `{label}` (not in DYNAMIC_ARGUMENTS)")
            return
        sent_req, sent_opt = site_keys
        sent_all = sent_req | sent_opt
        for sig in sigs:
            extra = sorted(sent_all - sig.all_keys)
            if extra:
                problems.append(
                    f"{loc}: `{label}` sends undeclared key(s) {', '.join(extra)} "
                    f"(Rust {sig.file}:{sig.line} declares {sorted(sig.all_keys)})"
                )
            missing = sorted(sig.required - sent_all)
            if missing:
                problems.append(
                    f"{loc}: `{label}` missing required parameter(s) {', '.join(missing)} "
                    f"(Rust {sig.file}:{sig.line})"
                )

    def check_android_plugin_command(
        loc: str, cmd: str, site_keys: tuple[set[str], set[str]] | None
    ) -> None:
        invoked_android_names.add(cmd)
        if cmd not in android_const_cmds:
            problems.append(
                f"{loc}: plugin command `brulion-android|{cmd}` missing from COMMANDS ({android_command_names_path})"
            )
        if cmd not in android_registered:
            problems.append(
                f"{loc}: plugin command `brulion-android|{cmd}` missing from generate_handler! ({android_lib_rs_path})"
            )
        if cmd not in android_allowed_perms:
            problems.append(
                f"{loc}: plugin command `brulion-android|{cmd}` not allowed in permissions/default.toml (expected allow-{cmd.replace('_', '-')})"
            )
        sigs = android_cmds.get(cmd, [])
        if sigs:
            check_keys(loc, f"plugin:brulion-android|{cmd}", site_keys, sigs)

    for site in sites:
        loc = f"{site.file}:{site.line}"
        if site.command is None:
            pair = (site.file, site.dynamic_helper or "")
            if pair in dynamic_commands:
                used_dynamic_cmds.add(pair)
                helper_calls, h_probs = extract_dynamic_helper_calls(
                    web_files[site.file], masked_web[site.file], pair[1], site.file
                )
                problems.extend(h_probs)
                for call_ln, cmd_lit in helper_calls:
                    check_android_plugin_command(f"{site.file}:{call_ln}", cmd_lit, site.arg_keys)
            else:
                problems.append(
                    f"{loc}: dynamic invoke() command name in `{site.dynamic_helper or '<top>'}` "
                    "(not in DYNAMIC_COMMANDS)"
                )
            continue

        if site.plugin is None:
            cmd = site.command
            invoked_app_names.add(cmd)
            if cmd not in app_registered:
                problems.append(
                    f"{loc}: invoked command `{cmd}` is not registered in {tauri_lib_rs_path} generate_handler!"
                )
            else:
                sigs = app_cmds.get(cmd, [])
                if sigs:
                    check_keys(loc, cmd, site.arg_keys, sigs)
        elif site.plugin == "brulion-android":
            check_android_plugin_command(loc, site.command, site.arg_keys)
        else:
            plug = site.plugin
            cmd = site.command
            plug_cmds = third_party_commands.get(plug)
            if not plug_cmds or cmd not in plug_cmds:
                problems.append(
                    f"{loc}: unknown third-party command `plugin:{plug}|{cmd}` (not in THIRD_PARTY_COMMANDS)"
                )
                continue
            init_pattern = rf"\btauri_plugin_{re.escape(plug)}\s*::\s*init\b"
            if not re.search(init_pattern, lib_rs_masked):
                problems.append(
                    f"{loc}: third-party plugin `{plug}` is not initialised in {tauri_lib_rs_path}"
                )
            if not any(p.startswith(f"{plug}:") for p in cap_permissions):
                problems.append(
                    f"{loc}: third-party plugin `{plug}` has no capability permission (`{plug}:*`)"
                )
            tp_req, tp_opt = plug_cmds[cmd]
            tp_sig = RustCommandSig(
                name=cmd,
                file=f"tauri-plugin-{plug}",
                line=0,
                required=tp_req,
                optional=tp_opt,
            )
            check_keys(loc, f"plugin:{plug}|{cmd}", site.arg_keys, [tp_sig])

    # 4. Window events parity
    dispatched, listened, dynamic_ev_files, ev_probs = scan_web_events(
        web_files, masked_web, constants
    )
    problems.extend(ev_probs)

    all_native_rs = {**tauri_rs_files, **android_rs_files}
    native_dispatched = scan_native_event_dispatchers(native_kt_files, all_native_rs)

    used_dynamic_ev: set[str] = set()
    for df in sorted(dynamic_ev_files):
        if df in dynamic_event_sites:
            used_dynamic_ev.add(df)
        else:
            problems.append(
                f"{df}: dynamic event name in CustomEvent/Event/addEventListener (not in DYNAMIC_EVENT_SITES)"
            )

    used_ev_no_listener: set[str] = set()
    for ev_name, locs in sorted(dispatched.items()):
        if ev_name not in listened:
            if ev_name in events_without_listener:
                used_ev_no_listener.add(ev_name)
            else:
                problems.append(
                    f"{locs[0]}: dispatched event `{ev_name}` has no addEventListener in web/src"
                )

    used_ev_no_dispatcher: set[str] = set()
    for ev_name, locs in sorted(listened.items()):
        if ev_name not in dispatched and ev_name not in native_dispatched:
            if ev_name in events_without_dispatcher:
                used_ev_no_dispatcher.add(ev_name)
            else:
                problems.append(
                    f"{locs[0]}: listened event `{ev_name}` has no dispatcher in web/src or src-tauri"
                )

    # 5. Stale allow-list entries fail
    for pair in sorted(set(dynamic_commands) - used_dynamic_cmds):
        problems.append(f"allow-list DYNAMIC_COMMANDS entry {pair} no longer matches anything")
    for pair in sorted(set(dynamic_arguments) - used_dynamic_args):
        problems.append(f"allow-list DYNAMIC_ARGUMENTS entry {pair} no longer matches anything")
    for path_key in sorted(set(dynamic_event_sites) - used_dynamic_ev):
        problems.append(f"allow-list DYNAMIC_EVENT_SITES entry `{path_key}` no longer matches anything")
    for ev_name in sorted(set(events_without_listener) - used_ev_no_listener):
        problems.append(
            f"allow-list EVENTS_WITHOUT_LISTENER entry `{ev_name}` no longer matches anything"
        )
    for ev_name in sorted(set(events_without_dispatcher) - used_ev_no_dispatcher):
        problems.append(
            f"allow-list EVENTS_WITHOUT_DISPATCHER entry `{ev_name}` no longer matches anything"
        )

    summary = ParitySummary(
        app_commands_registered=len(app_registered),
        android_commands_registered=len(android_registered),
        invoke_sites_read=len(sites),
        non_call_invoke_tokens=non_calls,
        uninvoked_app_commands=sorted(app_registered - invoked_app_names),
        uninvoked_android_commands=sorted(android_registered - invoked_android_names),
        web_dispatched_events=len(dispatched),
        web_listened_events=len(listened),
        native_dispatched_events=len(native_dispatched),
    )
    return problems, summary


# --- Repository loading -------------------------------------------------------------------------


def _is_non_test_web_source(rel: pathlib.PurePosixPath) -> bool:
    if rel.suffix not in (".ts", ".tsx"):
        return False
    parts = set(rel.parts)
    if "test" in parts or "__tests__" in parts or "wasm" in parts:
        return False
    name = rel.name
    if name.endswith(".d.ts") or ".test." in name or ".spec." in name:
        return False
    return True


def load_repo_sources(root: pathlib.Path) -> tuple[
    dict[str, str],
    dict[str, str],
    dict[str, str],
    str,
    dict[str, str],
    dict[str, str],
]:
    web_files: dict[str, str] = {}
    web_src = root / "web" / "src"
    for p in sorted(web_src.rglob("*")):
        if not p.is_file():
            continue
        rel_in_web = pathlib.PurePosixPath(p.relative_to(web_src).as_posix())
        if _is_non_test_web_source(rel_in_web):
            web_files[p.relative_to(root).as_posix()] = p.read_text(encoding="utf-8")

    tauri_rs: dict[str, str] = {}
    for p in sorted((root / "src-tauri" / "src").rglob("*.rs")):
        if p.is_file():
            tauri_rs[p.relative_to(root).as_posix()] = p.read_text(encoding="utf-8")

    android_rs: dict[str, str] = {}
    for p in sorted((root / "src-tauri" / "plugins" / "brulion-android" / "src").rglob("*.rs")):
        if p.is_file():
            android_rs[p.relative_to(root).as_posix()] = p.read_text(encoding="utf-8")

    android_toml_path = (
        root / "src-tauri" / "plugins" / "brulion-android" / "permissions" / "default.toml"
    )
    android_toml = android_toml_path.read_text(encoding="utf-8") if android_toml_path.exists() else ""

    caps: dict[str, str] = {}
    caps_dir = root / "src-tauri" / "capabilities"
    if caps_dir.exists():
        for p in sorted(caps_dir.rglob("*.json")):
            if p.is_file():
                caps[p.relative_to(root).as_posix()] = p.read_text(encoding="utf-8")

    kt_files: dict[str, str] = {}
    for p in sorted((root / "src-tauri").rglob("*.kt")):
        if not p.is_file():
            continue
        rel = p.relative_to(root).as_posix()
        if "/src/test/" in rel or "/src/androidTest/" in rel:
            continue
        kt_files[rel] = p.read_text(encoding="utf-8")

    return web_files, tauri_rs, android_rs, android_toml, caps, kt_files


# --- Self-tests ---------------------------------------------------------------------------------


def _fixture_check(
    web_files: dict[str, str],
    tauri_lib: str,
    *,
    android_lib: str = "tauri::generate_handler![ping]\n#[tauri::command]\nfn ping() {}",
    android_cmds: str = 'pub const COMMANDS: &[&str] = &["ping"];',
    android_toml: str = 'permissions = ["allow-ping"]',
    caps: dict[str, str] | None = None,
    kt_files: dict[str, str] | None = None,
    dynamic_commands: dict[tuple[str, str], str] | None = None,
    dynamic_event_sites: dict[str, str] | None = None,
) -> list[str]:
    probs, _ = check_parity(
        web_files=web_files,
        tauri_rs_files={"src-tauri/src/lib.rs": tauri_lib},
        tauri_lib_rs_path="src-tauri/src/lib.rs",
        android_rs_files={
            "src-tauri/plugins/brulion-android/src/lib.rs": android_lib,
            "src-tauri/plugins/brulion-android/src/command_names.rs": android_cmds,
        },
        android_lib_rs_path="src-tauri/plugins/brulion-android/src/lib.rs",
        android_command_names_path="src-tauri/plugins/brulion-android/src/command_names.rs",
        android_default_toml=android_toml,
        capabilities_files=caps or {},
        native_kt_files=kt_files or {},
        dynamic_commands=dynamic_commands if dynamic_commands is not None else {},
        dynamic_arguments={},
        dynamic_event_sites=dynamic_event_sites if dynamic_event_sites is not None else {},
        events_without_listener={},
        events_without_dispatcher={},
    )
    return probs


def run_self_tests() -> None:
    base_rs = """
#[tauri::command]
pub async fn open_vault(app: tauri::AppHandle, vault_path: String, label: Option<String>) {}
fn main() { tauri::generate_handler![open_vault]; }
"""

    # 1. Sound twin passes
    probs = _fixture_check(
        {"web/src/a.ts": "import { invoke } from '@tauri-apps/api/core';\ninvoke('open_vault', { vaultPath: '/tmp' });"},
        base_rs,
    )
    expect("self-test: sound command + keys passes", probs == [], "; ".join(probs))

    # 2. Missing from generate_handler!
    probs = _fixture_check(
        {"web/src/a.ts": "invoke('ghost_cmd', {});"},
        base_rs,
    )
    expect(
        "self-test: unregistered command fails",
        any("ghost_cmd" in p and "not registered" in p for p in probs),
        "; ".join(probs),
    )

    # 3. Plugin command missing from COMMANDS and missing from default.toml
    probs_cmds = _fixture_check(
        {"web/src/a.ts": "invoke('plugin:brulion-android|ping');"},
        base_rs,
        android_cmds="pub const COMMANDS: &[&str] = &[];",
    )
    expect(
        "self-test: plugin command missing from COMMANDS fails",
        any("missing from COMMANDS" in p for p in probs_cmds),
        "; ".join(probs_cmds),
    )
    probs_toml = _fixture_check(
        {"web/src/a.ts": "invoke('plugin:brulion-android|ping');"},
        base_rs,
        android_toml='permissions = []',
    )
    expect(
        "self-test: plugin command missing from default.toml fails",
        any("not allowed in permissions/default.toml" in p for p in probs_toml),
        "; ".join(probs_toml),
    )

    # 4. Undeclared key (Polish) — literal, typed identifier, and spread of typed parameter
    probs_lit = _fixture_check(
        {"web/src/a.ts": "invoke('open_vault', { vaultPath: 'x', ścieżka: 1 });"},
        base_rs,
    )
    expect(
        "self-test: undeclared literal key fails",
        any("undeclared key(s) ścieżka" in p for p in probs_lit),
        "; ".join(probs_lit),
    )
    probs_typed = _fixture_check(
        {
            "web/src/a.ts": (
                "interface BadArgs { vaultPath: string; ścieżka?: number }\n"
                "function go(args: BadArgs) { invoke('open_vault', args); }"
            )
        },
        base_rs,
    )
    expect(
        "self-test: undeclared key behind typed identifier fails",
        any("undeclared key(s) ścieżka" in p for p in probs_typed),
        "; ".join(probs_typed),
    )
    probs_spread = _fixture_check(
        {
            "web/src/a.ts": (
                "interface BadArgs { vaultPath: string; ścieżka?: number }\n"
                "function go(args: BadArgs) { invoke('open_vault', { ...args }); }"
            )
        },
        base_rs,
    )
    expect(
        "self-test: undeclared key behind spread of typed parameter fails",
        any("undeclared key(s) ścieżka" in p for p in probs_spread),
        "; ".join(probs_spread),
    )

    # 5. Missing required parameter
    probs_req = _fixture_check(
        {"web/src/a.ts": "invoke('open_vault', { label: 'only-opt' });"},
        base_rs,
    )
    expect(
        "self-test: missing required parameter fails",
        any("missing required parameter(s) vaultPath" in p for p in probs_req),
        "; ".join(probs_req),
    )

    # 6. Events: orphan dispatch, orphan listener, Kotlin-satisfied listener
    probs_od = _fixture_check(
        {"web/src/a.ts": "window.dispatchEvent(new CustomEvent('brulion:orphan-żółw'));"},
        base_rs,
    )
    expect(
        "self-test: orphan dispatched brulion:* event fails",
        any("brulion:orphan-żółw" in p and "no addEventListener" in p for p in probs_od),
        "; ".join(probs_od),
    )
    probs_ol = _fixture_check(
        {"web/src/a.ts": "window.addEventListener('brulion:ghost-in', fn);"},
        base_rs,
    )
    expect(
        "self-test: orphan listened brulion:* event fails",
        any("brulion:ghost-in" in p and "no dispatcher" in p for p in probs_ol),
        "; ".join(probs_ol),
    )
    probs_kt = _fixture_check(
        {"web/src/a.ts": "window.addEventListener('brulion:insets', fn);"},
        base_rs,
        kt_files={"src-tauri/plugins/brulion-android/android/src/main/A.kt": 'val js = "new CustomEvent(\'brulion:insets\')"'},
    )
    expect(
        "self-test: listener satisfied by Kotlin string passes",
        probs_kt == [],
        "; ".join(probs_kt),
    )

    # 7. Stale allow-list entry & dynamic name outside allow-list
    probs_stale = _fixture_check(
        {"web/src/a.ts": "invoke('open_vault', { vaultPath: '/v' });"},
        base_rs,
        dynamic_event_sites={"web/src/nonexistent.ts": "stale"},
    )
    expect(
        "self-test: stale allow-list entry fails",
        any("no longer matches anything" in p for p in probs_stale),
        "; ".join(probs_stale),
    )
    probs_dyn = _fixture_check(
        {"web/src/a.ts": "function f(c: string) { invoke(c); }"},
        base_rs,
    )
    expect(
        "self-test: dynamic invoke() name outside allow-list fails",
        any("dynamic invoke() command name" in p for p in probs_dyn),
        "; ".join(probs_dyn),
    )

    # An import under another name: a wrapper called `invoke` over it, and calls of the name itself
    renamed = "import {\n  invoke as tauriInvoke,\n  type Żółw,\n} from '@tauri-apps/api/core';\n"
    wrapper = (
        "const invoke = ((...call: Parameters<typeof tauriInvoke>) =>\n"
        "  tauriInvoke(...call)) as typeof tauriInvoke;\n"
    )
    probs_wrap = _fixture_check(
        {"web/src/a.ts": renamed + wrapper + "invoke('open_vault', { vaultPath: '/v' });"}, base_rs
    )
    expect("self-test: a wrapper over a renamed invoke passes", not probs_wrap, "; ".join(probs_wrap))
    for what, code, wanted in (
        ("a call through the wrapper", wrapper + "invoke('ghost_cmd', {});", "ghost_cmd"),
        ("a call of the renamed invoke", "tauriInvoke('ghost_cmd', {});", "ghost_cmd"),
        ("a call beside the wrapper", wrapper + "tauriInvoke('ghost_cmd', {});", "ghost_cmd"),
        ("a spread that no wrapper passes on", "tauriInvoke(...call);", "dynamic invoke()"),
    ):
        probs = _fixture_check({"web/src/a.ts": renamed + code}, base_rs)
        expect(f"self-test: {what} is still checked", any(wanted in p for p in probs), "; ".join(probs))

    # Split nativeBridge submodules importing a shared `export const invoke` wrapper
    shared_wrapper = (
        "import { invoke as tauriInvoke } from '@tauri-apps/api/core';\n"
        "export const invoke = ((...call: Parameters<typeof tauriInvoke>) =>\n"
        "  tauriInvoke(...call)) as typeof tauriInvoke;\n"
    )
    probs_split_ok = _fixture_check(
        {
            "web/src/rpc/nativeBridge/internal.ts": shared_wrapper,
            "web/src/rpc/nativeBridge/sub.ts": (
                "import { invoke } from './internal';\n"
                "export const go = () => invoke('open_vault', { vaultPath: '/v' });\n"
            ),
        },
        base_rs,
    )
    expect(
        "self-test: split nativeBridge submodule importing shared invoke wrapper passes",
        not probs_split_ok,
        "; ".join(probs_split_ok),
    )
    probs_split_bad = _fixture_check(
        {
            "web/src/rpc/nativeBridge/internal.ts": shared_wrapper,
            "web/src/rpc/nativeBridge/sub.ts": (
                "import { invoke } from './internal';\n"
                "export const bad = () => invoke('ghost_split_cmd', { ścieżka: 1 });\n"
            ),
        },
        base_rs,
    )
    expect(
        "self-test: split nativeBridge submodule unregistered command fails",
        any("ghost_split_cmd" in p and "not registered" in p for p in probs_split_bad),
        "; ".join(probs_split_bad),
    )

    # 8. Masking TS (strings, templates, comments, JSX text, regex, `${invoke(...)}`, type args with `;` and `=>`)
    ts_mask_sample = r"""
const s1 = "invoke('usuń_wszystko', { gęślą: 1 })";
const s2 = `invoke("usuń_wszystko", { gęślą: 1 })`;
// invoke("usuń_wszystko", { gęślą: 1 })
/* invoke("usuń_wszystko", { gęślą: 1 }) */
const rx = /invoke\("a"\)/g;
const el = <div>invoke("usuń_wszystko", { gęślą: 1 })</div>;
const tpl = `${invoke('open_vault', { vaultPath: 'a' })}`;
const typed = invoke<{ scheduled?: number; fn: (x: Map<string, number>) => void }>('open_vault', { vaultPath: 'b' });
"""
    probs_mask = _fixture_check({"web/src/a.tsx": ts_mask_sample}, base_rs)
    expect("self-test: TS masking ignores strings/comments/regex/JSX and keeps `${}` + complex generics", probs_mask == [], "; ".join(probs_mask))
    m_sites, _, m_probs = scan_invoke_sites(
        {"web/src/a.tsx": ts_mask_sample},
        {"web/src/a.tsx": mask_jsx_text(ts_mask_sample, mask_ts(ts_mask_sample))},
        {},
        {},
    )
    expect("self-test: TS masking reads exactly the 2 real invoke() sites", len(m_sites) == 2 and not m_probs, f"got {len(m_sites)}, probs={m_probs}")

    # 9. Rust masking & signature forms
    rust_sample = r"""
/// #[tauri::command]
/// fn in_doc_comment() {}
const S: &str = "#[tauri::command] fn in_str() {}";

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn complex_cmd<R: tauri::Runtime>(
    _rt: tauri::State<'_, AppState>,
    r#type: String,
    items: Option<Vec<(String, u8)>>,
) -> Result<(), String> { Ok(()) }

#[cfg(test)]
mod tests {
    #[tauri::command]
    fn test_only_cmd(secret: String) {}
}
fn main() { tauri::generate_handler![complex_cmd]; }
"""
    r_cmds, r_probs = parse_rust_commands({"src-tauri/src/lib.rs": rust_sample})
    expect(
        "self-test: Rust parser handles doc comments, strings, #[allow], pub(crate) async <R>, State, r#type, Option<Vec<(String, u8)>>, #[cfg(test)]",
        not r_probs
        and set(r_cmds.keys()) == {"complex_cmd"}
        and r_cmds["complex_cmd"][0].required == {"type"}
        and r_cmds["complex_cmd"][0].optional == {"items"},
        f"cmds={r_cmds}, probs={r_probs}",
    )

    # 10. Malformed inputs never raise
    malformed_cases = [
        ("", ""),
        ("Zażółć gęślą jaźń — sam polski tekst", "// Zażółć gęślą jaźń"),
        ("const s = 'unterminated", "const s = r#\"unterminated"),
        ("const t = `unterminated ${invoke(", "fn f() { generate_handler![a, b"),
    ]
    malformed_ok = True
    for ts_bad, rs_bad in malformed_cases:
        try:
            _fixture_check({"web/src/bad.ts": ts_bad}, rs_bad)
        except Exception as exc:
            malformed_ok = False
            expect("self-test: malformed input raised", False, str(exc))
    expect("self-test: malformed inputs never raise", malformed_ok)


def _load_gen_module(repo_root: pathlib.Path):
    import importlib.util

    gen_path = repo_root / "scripts/gen-tauri-commands.py"
    spec = importlib.util.spec_from_file_location("gen_tauri_commands", gen_path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load {gen_path}")
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod
    spec.loader.exec_module(mod)
    return mod


def run_tauri_contract_checks(repo_root: pathlib.Path) -> None:
    gen = _load_gen_module(repo_root)

    # Self-test 1: sound fixture covering Option + skip_serializing_if, fixed array, tagged enum,
    # shared input+output DTO, Channel<T>, and duplicate DTO disambiguation.
    app_rs = {
        "src-tauri/src/lib.rs": (
            "fn main() { tauri::generate_handler![alpha::cmd_a, beta::cmd_b, cmd_listen]; }"
        ),
        "src-tauri/src/alpha.rs": r"""
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunkDto {
    pub alpha_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default)]
    pub always_emitted: String,
    pub corners: [u32; 4],
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ActionDto {
    #[serde(rename_all = "camelCase")]
    Run { target_id: String },
    Stop,
}
#[tauri::command]
pub fn cmd_a(item: DiffHunkDto) -> Result<DiffHunkDto, String> {
    let _ = ActionDto::Stop;
    Ok(item)
}
""",
        "src-tauri/src/beta.rs": r"""
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunkDto {
    pub beta_flag: bool,
}
#[tauri::command]
pub fn cmd_b(opt: Option<String>) -> Result<DiffHunkDto, String> {
    let _ = opt;
    Ok(DiffHunkDto { beta_flag: true })
}
#[tauri::command]
pub fn cmd_listen(ch: tauri::ipc::Channel<serde_json::Value>) -> Result<(), String> {
    let _ = ch;
    Ok(())
}
""",
    }
    android_rs = {
        "src-tauri/plugins/brulion-android/src/command_names.rs": (
            'pub const COMMANDS: &[&str] = &["ping"];'
        ),
        "src-tauri/plugins/brulion-android/src/lib.rs": (
            "fn init() { tauri::generate_handler![commands::ping]; }"
        ),
        "src-tauri/plugins/brulion-android/src/commands.rs": (
            "#[tauri::command]\npub(crate) fn ping() -> Result<bool, String> { Ok(true) }"
        ),
    }
    generated, stats = gen.generate_from_sources(
        app_rs_files=app_rs,
        app_lib_rs_path="src-tauri/src/lib.rs",
        android_rs_files=android_rs,
        android_lib_rs_path="src-tauri/plugins/brulion-android/src/lib.rs",
        android_command_names_path="src-tauri/plugins/brulion-android/src/command_names.rs",
        external_dto_sources={},
    )
    expect(
        "self-test: generator emits disambiguated DTOs, fixed tuple, skip_serializing_if, shared default, Channel",
        stats["total_commands"] == 4
        and "export interface AlphaDiffHunkDto" in generated
        and "export interface BetaDiffHunkDto" in generated
        and "note?: string;" in generated
        and "alwaysEmitted: string;" in generated
        and "corners: [number, number, number, number];" in generated
        and "import type { Channel } from '@tauri-apps/api/core';" in generated
        and "'plugin:brulion-android|ping': { args: TauriEmptyArgs; result: boolean };" in generated,
        generated[:400],
    )

    # Self-test 2: fails loudly on unknown DTO type.
    bad_unknown = dict(app_rs)
    bad_unknown["src-tauri/src/beta.rs"] += (
        "\n#[tauri::command]\npub fn cmd_bad() -> Result<MissingDto, String> { todo!() }\n"
    )
    bad_unknown["src-tauri/src/lib.rs"] = (
        "fn main() { tauri::generate_handler![alpha::cmd_a, beta::cmd_b, cmd_listen, beta::cmd_bad]; }"
    )
    unknown_failed = False
    try:
        gen.generate_from_sources(
            bad_unknown,
            "src-tauri/src/lib.rs",
            android_rs,
            "src-tauri/plugins/brulion-android/src/lib.rs",
            "src-tauri/plugins/brulion-android/src/command_names.rs",
            {},
        )
    except gen.GenError as exc:
        unknown_failed = "MissingDto" in str(exc)
    expect("self-test: generator fails loudly on unknown DTO type", unknown_failed)

    # Self-test 3: fails loudly on unsupported #[serde(flatten)].
    bad_serde = dict(app_rs)
    bad_serde["src-tauri/src/beta.rs"] = r"""
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
pub struct FlatDto { #[serde(flatten)] pub inner: std::collections::HashMap<String, String> }
#[tauri::command]
pub fn cmd_b() -> Result<FlatDto, String> { todo!() }
#[tauri::command]
pub fn cmd_listen(ch: tauri::ipc::Channel<serde_json::Value>) -> Result<(), String> { let _ = ch; Ok(()) }
"""
    serde_failed = False
    try:
        gen.generate_from_sources(
            bad_serde,
            "src-tauri/src/lib.rs",
            android_rs,
            "src-tauri/plugins/brulion-android/src/lib.rs",
            "src-tauri/plugins/brulion-android/src/command_names.rs",
            {},
        )
    except gen.GenError as exc:
        serde_failed = "flatten" in str(exc)
    expect("self-test: generator fails loudly on unsupported serde(flatten)", serde_failed)

    # Self-test 4: dynamic invokeTyped call outside allow-list still fails parity.
    dyn_probs = _fixture_check(
        {"web/src/a.ts": "import { invokeTyped } from './internal';\ninvokeTyped(someVar, {});"},
        "#[tauri::command]\nfn open_vault(vault_path: String) {}\nfn main() { tauri::generate_handler![open_vault]; }",
    )
    expect(
        "self-test: dynamic invokeTyped() outside allow-list fails",
        any("dynamic invoke()" in p for p in dyn_probs),
        "; ".join(dyn_probs),
    )

    # Repository check 1: generated contract freshness.
    contract_path = repo_root / gen.DEFAULT_OUTPUT
    repo_generated, repo_stats = gen.generate_repo(repo_root)
    repo_current = contract_path.read_text(encoding="utf-8") if contract_path.exists() else ""
    expect(
        f"repository {gen.DEFAULT_OUTPUT} matches Rust command signatures/DTOs",
        repo_current == repo_generated,
        f"stale — regenerate with `{gen.REGEN_COMMAND}`",
    )

    # Repository check 2: every imported type from ./protocol.generated exists there.
    proto_text = (repo_root / "web/src/rpc/protocol.generated.ts").read_text(encoding="utf-8")
    proto_exports = set(re.findall(r"^export (?:interface|type) ([A-Za-z_]\w*)\b", proto_text, re.M))
    imp_m = re.search(r"import type \{([^}]+)\} from '\./protocol\.generated';", repo_generated)
    imported = [x.strip() for x in imp_m.group(1).split(",") if x.strip()] if imp_m else []
    missing_exports = [x for x in imported if x not in proto_exports]
    expect(
        "repository tauriCommands.generated.ts protocol imports exist",
        not missing_exports,
        f"missing in protocol.generated.ts: {missing_exports}",
    )

    # Repository check 3: no loose `invoke<unknown>` left in nativeBridge/.
    loose_hits: list[str] = []
    for fp in sorted((repo_root / "web/src/rpc/nativeBridge").glob("*.ts")):
        txt = fp.read_text(encoding="utf-8")
        for m in re.finditer(r"\binvoke(?:Typed)?\s*<\s*unknown\s*>", mask_ts(txt)):
            loose_hits.append(f"{fp.relative_to(repo_root)}:{line_of(txt, m.start())}")
    expect(
        "repository nativeBridge has zero loose invoke<unknown> sites",
        not loose_hits,
        ", ".join(loose_hits),
    )

    print(
        f"Contract: {repo_stats['app_commands']} app + {repo_stats['android_commands']} Android = "
        f"{repo_stats['total_commands']} commands, {repo_stats['generated_dtos']} DTOs, "
        f"{repo_stats['external_dtos']} imported DTOs."
    )


def main() -> int:
    run_self_tests()

    web_files, tauri_rs, android_rs, android_toml, caps, kt_files = load_repo_sources(ROOT)
    problems, summary = check_parity(
        web_files=web_files,
        tauri_rs_files=tauri_rs,
        tauri_lib_rs_path="src-tauri/src/lib.rs",
        android_rs_files=android_rs,
        android_lib_rs_path="src-tauri/plugins/brulion-android/src/lib.rs",
        android_command_names_path="src-tauri/plugins/brulion-android/src/command_names.rs",
        android_default_toml=android_toml,
        capabilities_files=caps,
        native_kt_files=kt_files,
    )

    expect(
        "repository Rust app commands parsed (non-empty)",
        summary.app_commands_registered > 0,
        f"count={summary.app_commands_registered}",
    )
    expect(
        "repository Android plugin commands parsed (non-empty)",
        summary.android_commands_registered > 0,
        f"count={summary.android_commands_registered}",
    )
    expect(
        "repository web invoke() sites and brulion:* events parity",
        len(problems) == 0,
        "; ".join(problems[:10]) + (f" (+{len(problems) - 10} more)" if len(problems) > 10 else ""),
    )

    run_tauri_contract_checks(ROOT)

    print()
    print(
        f"Summary: {summary.app_commands_registered} app commands, "
        f"{summary.android_commands_registered} Android plugin commands, "
        f"{summary.invoke_sites_read} invoke() sites read "
        f"({summary.non_call_invoke_tokens} non-call invoke tokens), "
        f"{summary.web_dispatched_events} web-dispatched / "
        f"{summary.web_listened_events} web-listened / "
        f"{summary.native_dispatched_events} native-dispatched brulion:* events."
    )
    if summary.uninvoked_app_commands:
        print(
            f"Info (not failed): registered app commands not directly invoked in web/src: "
            f"{', '.join(summary.uninvoked_app_commands)}"
        )
    if summary.uninvoked_android_commands:
        print(
            f"Info (not failed): registered Android plugin commands not directly invoked in web/src: "
            f"{', '.join(summary.uninvoked_android_commands)}"
        )
    if problems:
        print("\nParity problems:")
        for p in problems:
            print(f"  {p}")
    print(f"tst_ipc_parity: {'FAILED, ' + str(failed) + ' failure(s)' if failed else 'all passed'}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
