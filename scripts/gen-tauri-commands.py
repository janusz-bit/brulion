#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Generates `web/src/rpc/tauriCommands.generated.ts` from `src-tauri/` Rust command signatures
and DTO definitions (plus `brulion-android` plugin commands and the two `brulion-app-host` DTOs
referenced by `src-tauri`).

Zero external dependencies (Python 3 stdlib only). Fails loudly on any unparseable signature,
unsupported `#[serde(...)]` attribute, unknown Rust type, or missing/ambiguous DTO definition.

Usage:
    python3 scripts/gen-tauri-commands.py [--check] [<output path>]
"""

from __future__ import annotations

import pathlib
import re
import sys
from dataclasses import dataclass, field

DEFAULT_OUTPUT = "web/src/rpc/tauriCommands.generated.ts"
REGEN_COMMAND = "python3 scripts/gen-tauri-commands.py"

EXTERNAL_PROTOCOL_TYPES = frozenset(
    {
        "AgentDrawingPreview",
        "AgentProposedChange",
        "AgentQuestionCard",
        "CsvImportOptionsDto",
        "GymExercisesResult",
        "IoCsvAnalysisResult",
        "PluginTranscriptEventDto",
        "ReminderSoundMode",
        "SyncStateKind",
        "ThemeMode",
    }
)
EXTERNAL_DTO_FILES: dict[str, str] = {
    "KeychainStatusDto": "rust/crates/brulion-app-host/src/keychain.rs",
    "PersistedClipperConfig": "rust/crates/brulion-app-host/src/paths.rs",
}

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

NUMERIC_TYPES = frozenset(
    {"u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64"}
)

STRING_TYPES = frozenset({"String", "str", "char", "PathBuf", "OsString"})

RESERVED_TS_NAMES = frozenset(
    {
        "Channel",
        "TauriCommandMap",
        "TauriCommandName",
        "TauriCommandArgs",
        "TauriCommandResult",
        "TauriEmptyArgs",
        *EXTERNAL_PROTOCOL_TYPES,
    }
)


class GenError(RuntimeError):
    """Raised whenever Rust sources cannot be translated faithfully without guessing."""


# --- Scanners & bracket helpers ----------------------------------------------------------------


def line_of(text: str, pos: int) -> int:
    return text.count("\n", 0, pos) + 1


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


def mask_rust(text: str, strip_cfg_test: bool = True) -> str:
    """Blanks Rust comments (including nested block comments), string/raw/byte/C literals,
    char literals (not lifetimes), and optionally `#[cfg(test)] mod ... { ... }` bodies.
    Preserves length and newline offsets 1:1."""
    n = len(text)
    out = list(text)
    i = 0

    def blank(idx: int) -> None:
        if out[idx] != "\n":
            out[idx] = " "

    while i < n:
        c = text[i]
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                blank(i)
                i += 1
            continue
        if c == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            blank(i)
            blank(i + 1)
            i += 2
            while i < n and depth > 0:
                if text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    depth += 1
                    blank(i)
                    blank(i + 1)
                    i += 2
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    depth -= 1
                    blank(i)
                    blank(i + 1)
                    i += 2
                else:
                    blank(i)
                    i += 1
            continue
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
                        blank(idx)
                    j += 1
                    end_seq = '"' + ("#" * hashes)
                    end_pos = text.find(end_seq, j)
                    stop = (end_pos + len(end_seq)) if end_pos >= 0 else n
                    for idx in range(j, stop):
                        blank(idx)
                    i = stop
                    continue
        if c == '"' or (
            c in ("b", "c")
            and i + 1 < n
            and text[i + 1] == '"'
            and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_"))
        ):
            start_q = i + 1 if c in ("b", "c") else i
            for idx in range(i, start_q + 1):
                blank(idx)
            i = start_q + 1
            while i < n:
                if text[i] == "\\":
                    blank(i)
                    if i + 1 < n:
                        blank(i + 1)
                    i += 2
                    continue
                if text[i] == '"':
                    blank(i)
                    i += 1
                    break
                blank(i)
                i += 1
            continue
        if c == "'":
            if i + 2 < n and text[i + 1] == "\\":
                j = i + 2
                while j < n and text[j] != "'" and text[j] != "\n" and j - i <= 12:
                    j += 1
                if j < n and text[j] == "'":
                    for idx in range(i, j + 1):
                        blank(idx)
                    i = j + 1
                    continue
            elif i + 2 < n and text[i + 1] != "'" and text[i + 1] != "\n" and text[i + 2] == "'":
                for idx in range(i, i + 3):
                    blank(idx)
                i += 3
                continue
        i += 1

    res = "".join(out)
    if strip_cfg_test:
        res = _blank_cfg_test_modules(res)
    return res


def _blank_cfg_test_modules(masked: str) -> str:
    out = list(masked)
    n = len(masked)
    for m in re.finditer(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]", masked):
        pos = m.end()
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
        mod_match = re.match(r"(?:pub(?:\([^)]*\))?\s+)?mod\s+[A-Za-z_]\w*\s*\{", masked[pos:])
        if not mod_match:
            continue
        brace_open = pos + mod_match.end() - 1
        brace_close = find_matching(masked, brace_open, "{", "}")
        stop = brace_close + 1 if brace_close >= 0 else n
        for idx in range(m.start(), stop):
            if out[idx] != "\n":
                out[idx] = " "
    return "".join(out)


def split_top_level(text: str, masked: str, sep: str = ",") -> list[tuple[int, int]]:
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
            if i + 1 < n and masked[i + 1] not in ("=", "<", " "):
                angle += 1
        elif ch == ">":
            prev = masked[i - 1] if i > 0 else ""
            if prev not in ("=", "-") and angle > 0:
                angle -= 1
        elif ch == sep and paren == 0 and brace == 0 and brack == 0 and angle == 0:
            parts.append((start, i))
            start = i + 1
        i += 1
    parts.append((start, n))
    return parts


def snake_to_camel(name: str) -> str:
    stripped = name.lstrip("_")
    parts = [p for p in stripped.split("_") if p]
    if not parts:
        return stripped
    return parts[0] + "".join(p[:1].upper() + p[1:] for p in parts[1:])


def snake_to_pascal(name: str) -> str:
    parts = [p for p in re.split(r"[^A-Za-z0-9]+", name) if p]
    return "".join(p[:1].upper() + p[1:] for p in parts)


def rename_ident(name: str, rule: str | None) -> str:
    if rule is None:
        return name
    if rule == "camelCase":
        # Rust enum variants are PascalCase (e.g. `Pull` -> `pull`, `MyVar` -> `myVar`).
        if "_" in name:
            return snake_to_camel(name)
        return name[:1].lower() + name[1:] if name else name
    if rule == "lowercase":
        return name.lower()
    if rule == "kebab-case":
        if "_" in name:
            return name.lstrip("_").replace("_", "-").lower()
        return re.sub(r"(?<!^)(?=[A-Z])", "-", name).lower()
    if rule == "snake_case":
        if "_" in name:
            return name
        return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()
    raise GenError(f"unsupported serde rename_all rule: {rule!r}")


# --- Attribute parsing -------------------------------------------------------------------------


@dataclass
class SerdeAttrs:
    rename_all: str | None = None
    rename: str | None = None
    skip: bool = False
    skip_serializing_if: str | None = None
    has_default: bool = False
    tag: str | None = None


def _parse_serde_attr_body(raw_body: str, loc: str) -> SerdeAttrs:
    attrs = SerdeAttrs()
    # Mask strings before splitting on top-level commas.
    masked_body = mask_rust(raw_body, strip_cfg_test=False)
    for start, end in split_top_level(raw_body, masked_body, ","):
        item = raw_body[start:end].strip()
        if not item:
            continue
        if item == "default":
            attrs.has_default = True
        elif item == "skip":
            attrs.skip = True
        elif m := re.fullmatch(r'rename_all\s*=\s*"([^"]+)"', item):
            val = m.group(1)
            if val not in ("camelCase", "lowercase", "kebab-case", "snake_case"):
                raise GenError(f"{loc}: unsupported serde rename_all = {val!r}")
            attrs.rename_all = val
        elif m := re.fullmatch(r'rename\s*=\s*"([^"]+)"', item):
            attrs.rename = m.group(1)
        elif m := re.fullmatch(r'tag\s*=\s*"([^"]+)"', item):
            attrs.tag = m.group(1)
        elif m := re.fullmatch(r'skip_serializing_if\s*=\s*"([^"]+)"', item):
            attrs.skip_serializing_if = m.group(1)
        elif re.fullmatch(r'default\s*=\s*"[^"]+"', item):
            attrs.has_default = True
        elif re.fullmatch(r'alias\s*=\s*"[^"]+"', item):
            continue
        elif re.fullmatch(r'deserialize_with\s*=\s*"[^"]+"', item):
            continue
        else:
            raise GenError(f"{loc}: unsupported #[serde(...)] item `{item}`")
    return attrs


def _merge_serde_attrs(base: SerdeAttrs, extra: SerdeAttrs, loc: str) -> SerdeAttrs:
    if extra.rename_all is not None:
        base.rename_all = extra.rename_all
    if extra.rename is not None:
        base.rename = extra.rename
    if extra.skip:
        base.skip = True
    if extra.skip_serializing_if is not None:
        base.skip_serializing_if = extra.skip_serializing_if
    if extra.has_default:
        base.has_default = True
    if extra.tag is not None:
        if base.tag is not None and base.tag != extra.tag:
            raise GenError(f"{loc}: conflicting serde tag attributes")
        base.tag = extra.tag
    return base


def _collect_leading_attrs(source: str, masked: str, item_start: int) -> tuple[SerdeAttrs, str]:
    """Walks backwards over contiguous `#[...]` attributes attached to an item starting at `item_start`.
    Returns merged `SerdeAttrs` and the start offset (never crossing `;`, `{`, or `}`)."""
    # Find the earliest contiguous attribute block preceding `item_start`.
    pos = item_start
    spans: list[tuple[int, int]] = []
    while True:
        j = pos - 1
        while j >= 0 and masked[j] in " \t\r\n":
            j -= 1
        if j < 0 or masked[j] != "]":
            break
        # Find matching `[` walking backwards.
        depth = 0
        k = j
        while k >= 0:
            if masked[k] == "]":
                depth += 1
            elif masked[k] == "[":
                depth -= 1
                if depth == 0:
                    break
            k -= 1
        if k < 0:
            break
        h = k - 1
        while h >= 0 and masked[h] in " \t\r\n":
            h -= 1
        if h >= 0 and masked[h] == "#":
            # Skip inner attributes `#![...]`
            if k - h > 1 and "!" in masked[h + 1 : k]:
                break
            spans.append((k + 1, j))
            pos = h
            continue
        break
    spans.reverse()
    merged = SerdeAttrs()
    for a_s, a_e in spans:
        raw = source[a_s:a_e].strip()
        if m := re.match(r"^serde\s*\((.*)\)$", raw, re.S):
            extra = _parse_serde_attr_body(m.group(1), f"line {line_of(source, a_s)}")
            _merge_serde_attrs(merged, extra, f"line {line_of(source, a_s)}")
    return merged, str(pos)


# --- Rust type AST -----------------------------------------------------------------------------


@dataclass(frozen=True)
class RustType:
    kind: str  # 'unit' | 'prim' | 'option' | 'vec' | 'map' | 'set' | 'tuple' | 'channel' | 'json' | 'named' | 'result'
    name: str = ""
    args: tuple[RustType, ...] = ()
    module_hint: str | None = None


def _strip_outer_parens(s: str) -> str:
    s = s.strip()
    while s.startswith("(") and s.endswith(")"):
        m = find_matching(s, 0, "(", ")")
        if m == len(s) - 1:
            inner = s[1:-1].strip()
            if inner == "":
                return "()"
            # Keep tuple syntax if there's a top-level comma.
            if len(split_top_level(inner, inner, ",")) > 1:
                return s
            s = inner
        else:
            break
    return s


def parse_rust_type(raw: str, loc: str) -> RustType:
    s = " ".join(raw.split()).strip()
    if not s:
        raise GenError(f"{loc}: empty Rust type")
    s = _strip_outer_parens(s)
    if s == "()":
        return RustType(kind="unit")
    # Strip leading reference / lifetime (e.g. `&str`, `&'a str`).
    s = re.sub(r"^&\s*(?:'\w+\s*)?(?:mut\s+)?", "", s)
    # Fixed-size array `[T; N]`
    if s.startswith("[") and s.endswith("]") and find_matching(s, 0, "[", "]") == len(s) - 1:
        inner = s[1:-1].strip()
        semi = split_top_level(inner, inner, ";")
        elem = parse_rust_type(inner[semi[0][0] : semi[0][1]].strip(), loc)
        if len(semi) == 2:
            count_raw = inner[semi[1][0] : semi[1][1]].strip()
            if count_raw.isdigit() and 1 <= int(count_raw) <= 8:
                return RustType(kind="tuple", args=(elem,) * int(count_raw))
        return RustType(kind="vec", args=(elem,))
    # Tuple `(A, B, ...)`
    if s.startswith("(") and s.endswith(")") and find_matching(s, 0, "(", ")") == len(s) - 1:
        inner = s[1:-1].strip()
        parts = [inner[a:b].strip() for a, b in split_top_level(inner, inner, ",") if inner[a:b].strip()]
        return RustType(kind="tuple", args=tuple(parse_rust_type(p, loc) for p in parts))

    # Path with optional generic arguments `foo::bar::Baz<A, B>`
    angle = s.find("<")
    if angle >= 0:
        close_a = find_matching(s, angle, "<", ">")
        if close_a != len(s) - 1:
            raise GenError(f"{loc}: unsupported Rust type syntax `{raw}`")
        path = s[:angle].strip()
        args_str = s[angle + 1 : close_a].strip()
        # Drop lifetime args like `'static`
        raw_args = [
            args_str[a:b].strip()
            for a, b in split_top_level(args_str, args_str, ",")
            if args_str[a:b].strip() and not args_str[a:b].strip().startswith("'")
        ]
        parsed_args = tuple(parse_rust_type(a, loc) for a in raw_args)
    else:
        path = s
        parsed_args = ()

    if not re.fullmatch(r"(?:::)?[A-Za-z_]\w*(?:::[A-Za-z_]\w*)*", path):
        raise GenError(f"{loc}: unsupported Rust type path `{raw}`")

    segments = [seg for seg in path.split("::") if seg]
    head = segments[-1]
    module_hint = segments[-2] if len(segments) >= 2 else None

    if head == "Option" and len(parsed_args) == 1:
        return RustType(kind="option", args=parsed_args)
    if head == "Vec" and len(parsed_args) == 1:
        return RustType(kind="vec", args=parsed_args)
    if head in ("Box", "Arc", "Rc", "Cow") and len(parsed_args) == 1:
        return parsed_args[0]
    if head in ("HashMap", "BTreeMap") and len(parsed_args) == 2:
        return RustType(kind="map", args=parsed_args)
    if head in ("HashSet", "BTreeSet") and len(parsed_args) == 1:
        return RustType(kind="set", args=parsed_args)
    if head == "Channel" and len(parsed_args) == 1:
        return RustType(kind="channel", args=parsed_args)
    if head == "Result" and len(parsed_args) in (1, 2):
        return RustType(kind="result", args=parsed_args)
    if head == "JsonValue" or (head == "Value" and module_hint in (None, "serde_json")):
        return RustType(kind="json")
    if head == "bool" and not parsed_args:
        return RustType(kind="prim", name="boolean")
    if head in NUMERIC_TYPES and not parsed_args:
        return RustType(kind="prim", name="number")
    if head in STRING_TYPES and not parsed_args:
        return RustType(kind="prim", name="string")
    if parsed_args:
        raise GenError(f"{loc}: unsupported generic Rust type `{raw}`")
    return RustType(kind="named", name=head, module_hint=module_hint)


# --- DTO definitions ---------------------------------------------------------------------------


@dataclass
class StructField:
    rust_name: str
    json_name: str
    ty: RustType
    has_default: bool
    skip_serializing_if: bool
    loc: str


@dataclass
class EnumVariant:
    rust_name: str
    json_name: str
    fields: list[StructField] = field(default_factory=list)


@dataclass
class TypeDef:
    name: str
    kind: str  # 'struct' | 'tuple_struct' | 'unit_struct' | 'enum' | 'alias'
    file: str
    line: int
    serde: SerdeAttrs
    fields: list[StructField] = field(default_factory=list)
    tuple_types: list[RustType] = field(default_factory=list)
    variants: list[EnumVariant] = field(default_factory=list)
    alias_target: RustType | None = None
    ts_name: str = ""  # populated during disambiguation


def _strip_leading_field_attrs(orig: str, masked: str, loc: str) -> tuple[SerdeAttrs, str]:
    attrs = SerdeAttrs()
    pos = 0
    n = len(masked)
    while pos < n:
        while pos < n and masked[pos] in " \t\r\n":
            pos += 1
        if pos < n and masked[pos] == "#":
            ab = masked.find("[", pos)
            if ab < 0:
                raise GenError(f"{loc}: unterminated attribute")
            ac = find_matching(masked, ab, "[", "]")
            if ac < 0:
                raise GenError(f"{loc}: unterminated attribute")
            raw = orig[ab + 1 : ac].strip()
            if m := re.match(r"^serde\s*\((.*)\)$", raw, re.S):
                extra = _parse_serde_attr_body(m.group(1), loc)
                _merge_serde_attrs(attrs, extra, loc)
            pos = ac + 1
            continue
        break
    return attrs, orig[pos:].strip()


def _parse_struct_fields(body_orig: str, body_mask: str, rename_all: str | None, loc: str) -> list[StructField]:
    fields: list[StructField] = []
    for f_s, f_e in split_top_level(body_orig, body_mask, ","):
        seg_orig = body_orig[f_s:f_e]
        seg_mask = body_mask[f_s:f_e]
        if not seg_mask.strip():
            continue
        f_attrs, rest_orig = _strip_leading_field_attrs(seg_orig, seg_mask, loc)
        if f_attrs.skip:
            continue
        rest_mask = mask_rust(rest_orig, strip_cfg_test=False)
        colon = rest_mask.find(":")
        if colon < 0:
            raise GenError(f"{loc}: unreadable struct field `{rest_orig}`")
        name_part = re.sub(r"^pub(?:\s*\([^)]*\))?\s+", "", rest_mask[:colon].strip()).strip()
        if name_part.startswith("r#"):
            rust_name = name_part[2:]
        else:
            rust_name = name_part
        if not re.fullmatch(r"[A-Za-z_]\w*", rust_name):
            raise GenError(f"{loc}: unreadable struct field name `{name_part}`")
        ty_raw = rest_orig[colon + 1 :].strip()
        ty = parse_rust_type(ty_raw, f"{loc} field `{rust_name}`")
        json_name = f_attrs.rename if f_attrs.rename is not None else rename_ident(rust_name, rename_all)
        fields.append(
            StructField(
                rust_name=rust_name,
                json_name=json_name,
                ty=ty,
                has_default=f_attrs.has_default,
                skip_serializing_if=f_attrs.skip_serializing_if is not None,
                loc=f"{loc} field `{rust_name}`",
            )
        )
    return fields


def parse_type_defs(files: dict[str, str]) -> list[TypeDef]:
    defs: list[TypeDef] = []
    item_re = re.compile(
        r"(?:^|(?<=[;\}\n]))[ \t]*(?:pub(?:\s*\([^)]*\))?\s+)?(struct|enum|type)\s+([A-Za-z_]\w*)\b"
    )
    for rel_path, source in sorted(files.items()):
        # Skip test-only helper files under `*/tests/*`
        parts = pathlib.PurePosixPath(rel_path).parts
        if "tests" in parts:
            continue
        masked = mask_rust(source, strip_cfg_test=True)
        n = len(masked)
        for m in item_re.finditer(masked):
            kw = m.group(1)
            name = m.group(2)
            # Ignore `type Foo = ...` inside trait/impl blocks by verifying brace depth == 0.
            brace_depth = 0
            for ch in masked[: m.start()]:
                if ch == "{":
                    brace_depth += 1
                elif ch == "}":
                    brace_depth = max(0, brace_depth - 1)
            if brace_depth != 0:
                continue

            ln = line_of(source, m.start(1))
            loc = f"{rel_path}:{ln} ({kw} {name})"
            # Find actual start of visibility/keyword token for attribute walk-back.
            kw_pos = m.start(1)
            before_line = masked[masked.rfind("\n", 0, kw_pos) + 1 : kw_pos]
            if pub_m := re.search(r"\bpub(?:\s*\([^)]*\))?\s*$", before_line):
                item_start = masked.rfind("\n", 0, kw_pos) + 1 + pub_m.start()
            else:
                item_start = kw_pos

            try:
                attrs, _ = _collect_leading_attrs(source, masked, item_start)
            except GenError:
                # Defer errors until the type is actually referenced by a command!
                # Internal non-IPC structs may use serde features the IPC contract does not.
                continue

            cur = m.end()
            while cur < n and masked[cur] in " \t\r\n":
                cur += 1
            # Skip generic declarations (rare on IPC DTOs; record & fail only if referenced)
            has_generics = False
            if cur < n and masked[cur] == "<":
                gen_end = find_matching(masked, cur, "<", ">")
                if gen_end < 0:
                    continue
                has_generics = True
                cur = gen_end + 1
                while cur < n and masked[cur] in " \t\r\n":
                    cur += 1
            # Skip `where ...` clause before `{`
            if re.match(r"where\b", masked[cur:]):
                brace = masked.find("{", cur)
                semi = masked.find(";", cur)
                if brace >= 0 and (semi < 0 or brace < semi):
                    cur = brace
                elif semi >= 0:
                    cur = semi

            if kw == "type":
                if cur >= n or masked[cur] != "=":
                    continue
                semi = masked.find(";", cur)
                if semi < 0:
                    continue
                if has_generics:
                    continue
                rhs = source[cur + 1 : semi].strip()
                try:
                    target = parse_rust_type(rhs, loc)
                except GenError:
                    continue
                defs.append(
                    TypeDef(
                        name=name,
                        kind="alias",
                        file=rel_path,
                        line=ln,
                        serde=attrs,
                        alias_target=target,
                    )
                )
                continue

            if kw == "struct":
                if cur >= n:
                    continue
                if masked[cur] == ";":
                    defs.append(TypeDef(name=name, kind="unit_struct", file=rel_path, line=ln, serde=attrs))
                elif masked[cur] == "(":
                    close_p = find_matching(masked, cur, "(", ")")
                    if close_p < 0 or has_generics:
                        continue
                    inner_o = source[cur + 1 : close_p]
                    inner_m = masked[cur + 1 : close_p]
                    tuple_tys: list[RustType] = []
                    ok = True
                    for s, e in split_top_level(inner_o, inner_m, ","):
                        seg = inner_m[s:e].strip()
                        if not seg:
                            continue
                        orig_seg = re.sub(r"^\s*pub(?:\s*\([^)]*\))?\s+", "", inner_o[s:e]).strip()
                        try:
                            tuple_tys.append(parse_rust_type(orig_seg, loc))
                        except GenError:
                            ok = False
                            break
                    if ok:
                        defs.append(
                            TypeDef(
                                name=name,
                                kind="tuple_struct",
                                file=rel_path,
                                line=ln,
                                serde=attrs,
                                tuple_types=tuple_tys,
                            )
                        )
                elif masked[cur] == "{":
                    close_b = find_matching(masked, cur, "{", "}")
                    if close_b < 0 or has_generics:
                        continue
                    defs.append(
                        TypeDef(
                            name=name,
                            kind="struct",
                            file=rel_path,
                            line=ln,
                            serde=attrs,
                            # Raw body kept via lazy? Parse eagerly; if a non-IPC struct fails, skip unless needed.
                            fields=_try_parse_fields(
                                source[cur + 1 : close_b],
                                masked[cur + 1 : close_b],
                                attrs.rename_all,
                                loc,
                            ),
                        )
                    )
                continue

            if kw == "enum":
                if cur >= n or masked[cur] != "{" or has_generics:
                    continue
                close_b = find_matching(masked, cur, "{", "}")
                if close_b < 0:
                    continue
                variants = _try_parse_variants(
                    source[cur + 1 : close_b],
                    masked[cur + 1 : close_b],
                    attrs,
                    loc,
                )
                if variants is not None:
                    defs.append(
                        TypeDef(
                            name=name,
                            kind="enum",
                            file=rel_path,
                            line=ln,
                            serde=attrs,
                            variants=variants,
                        )
                    )
    return defs


# Store parse errors on sentinel so unreferenced internal Rust structs never block generation,
# while any referenced IPC DTO fails loudly with the exact file:line reason!
def _try_parse_fields(
    body_orig: str, body_mask: str, rename_all: str | None, loc: str
) -> list[StructField]:
    try:
        return _parse_struct_fields(body_orig, body_mask, rename_all, loc)
    except GenError as exc:
        return [
            StructField(
                rust_name="__gen_error__",
                json_name=str(exc),
                ty=RustType(kind="unit"),
                has_default=False,
                skip_serializing_if=False,
                loc=loc,
            )
        ]


def _try_parse_variants(
    body_orig: str, body_mask: str, enum_attrs: SerdeAttrs, loc: str
) -> list[EnumVariant] | None:
    variants: list[EnumVariant] = []
    for v_s, v_e in split_top_level(body_orig, body_mask, ","):
        seg_orig = body_orig[v_s:v_e]
        seg_mask = body_mask[v_s:v_e]
        if not seg_mask.strip():
            continue
        try:
            v_attrs, rest_orig = _strip_leading_field_attrs(seg_orig, seg_mask, loc)
        except GenError as exc:
            return [EnumVariant(rust_name="__gen_error__", json_name=str(exc))]
        if v_attrs.skip:
            continue
        rest_mask = mask_rust(rest_orig, strip_cfg_test=False)
        vm = re.match(r"([A-Za-z_]\w*)\s*", rest_mask)
        if not vm:
            return [EnumVariant(rust_name="__gen_error__", json_name=f"{loc}: unreadable enum variant `{rest_orig}`")]
        rust_name = vm.group(1)
        json_name = (
            v_attrs.rename if v_attrs.rename is not None else rename_ident(rust_name, enum_attrs.rename_all)
        )
        tail = rest_mask[vm.end() :].lstrip()
        if not tail:
            variants.append(EnumVariant(rust_name=rust_name, json_name=json_name))
        elif tail.startswith("{"):
            ob = rest_mask.find("{", vm.end())
            cb = find_matching(rest_mask, ob, "{", "}")
            if cb < 0:
                return [EnumVariant(rust_name="__gen_error__", json_name=f"{loc}: unterminated variant `{rust_name}`")]
            if enum_attrs.tag is None:
                return [
                    EnumVariant(
                        rust_name="__gen_error__",
                        json_name=f"{loc}: externally tagged struct variant `{rust_name}` is unsupported without #[serde(tag = \"...\")]",
                    )
                ]
            v_rename_all = v_attrs.rename_all or enum_attrs.rename_all
            try:
                v_fields = _parse_struct_fields(
                    rest_orig[ob + 1 : cb], rest_mask[ob + 1 : cb], v_rename_all, f"{loc}::{rust_name}"
                )
            except GenError as exc:
                return [EnumVariant(rust_name="__gen_error__", json_name=str(exc))]
            variants.append(EnumVariant(rust_name=rust_name, json_name=json_name, fields=v_fields))
        else:
            return [
                EnumVariant(
                    rust_name="__gen_error__",
                    json_name=f"{loc}: tuple enum variant `{rust_name}` is unsupported",
                )
            ]
    return variants


# --- Command extraction ------------------------------------------------------------------------


@dataclass
class CommandParam:
    json_name: str
    ty: RustType
    optional: bool
    loc: str


@dataclass
class CommandSig:
    js_name: str
    rust_name: str
    file: str
    line: int
    params: list[CommandParam]
    result: RustType


def parse_commands_in_files(files: dict[str, str]) -> dict[str, list[CommandSig]]:
    commands: dict[str, list[CommandSig]] = {}
    cmd_attr_re = re.compile(r"#\s*\[\s*(?:tauri::)?command\b")
    for rel_path, source in sorted(files.items()):
        masked = mask_rust(source, strip_cfg_test=True)
        n = len(masked)
        for m in cmd_attr_re.finditer(masked):
            ln = line_of(source, m.start())
            open_b = masked.find("[", m.start())
            close_b = find_matching(masked, open_b, "[", "]")
            if close_b < 0:
                raise GenError(f"{rel_path}:{ln}: unterminated #[tauri::command] attribute")
            attr_orig = source[open_b : close_b + 1]
            keep_snake = bool(re.search(r'rename_all\s*=\s*"snake_case"', attr_orig))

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

            fn_m = re.match(r"(?:pub(?:\s*\([^)]*\))?\s+)?(?:async\s+)?fn\s+([A-Za-z_]\w*)\s*", masked[pos:])
            if not fn_m:
                raise GenError(f"{rel_path}:{ln}: #[tauri::command] not followed by readable fn")
            fn_name = fn_m.group(1)
            loc = f"{rel_path}:{ln} (command `{fn_name}`)"
            cur = pos + fn_m.end()
            if cur < n and masked[cur] == "<":
                gen_end = find_matching(masked, cur, "<", ">")
                if gen_end < 0:
                    raise GenError(f"{loc}: unterminated generics")
                cur = gen_end + 1
            while cur < n and masked[cur] in " \t\r\n":
                cur += 1
            if cur >= n or masked[cur] != "(":
                raise GenError(f"{loc}: expected `(`")
            params_end = find_matching(masked, cur, "(", ")")
            if params_end < 0:
                raise GenError(f"{loc}: unterminated parameter list")

            params_orig = source[cur + 1 : params_end]
            params_mask = masked[cur + 1 : params_end]
            params: list[CommandParam] = []
            for p_s, p_e in split_top_level(params_orig, params_mask, ","):
                seg_orig = params_orig[p_s:p_e].strip()
                seg_mask = params_mask[p_s:p_e].strip()
                if not seg_mask:
                    continue
                while seg_mask.startswith("#"):
                    ab = seg_mask.find("[")
                    ac = find_matching(seg_mask, ab, "[", "]")
                    if ab < 0 or ac < 0:
                        raise GenError(f"{loc}: unterminated parameter attribute")
                    seg_orig = seg_orig[ac + 1 :].lstrip()
                    seg_mask = seg_mask[ac + 1 :].lstrip()
                colon = seg_mask.find(":")
                if colon < 0:
                    raise GenError(f"{loc}: unreadable parameter `{seg_orig}`")
                pat = re.sub(r"^mut\s+", "", seg_mask[:colon].strip())
                if pat.startswith("r#"):
                    pat = pat[2:]
                if not re.fullmatch(r"[A-Za-z_]\w*", pat):
                    raise GenError(f"{loc}: unsupported parameter pattern `{pat}`")
                ty_raw = seg_orig[colon + 1 :].strip()
                if _is_injected_type(ty_raw):
                    continue
                ty = parse_rust_type(ty_raw, f"{loc} param `{pat}`")
                key = pat.lstrip("_") if keep_snake else snake_to_camel(pat)
                params.append(CommandParam(json_name=key, ty=ty, optional=(ty.kind == "option"), loc=loc))

            after_mask = masked[params_end + 1 :]
            after_orig = source[params_end + 1 :]
            brace_pos = after_mask.find("{")
            if brace_pos < 0:
                raise GenError(f"{loc}: missing function body `{{`")
            header_mask = after_mask[:brace_pos]
            header_orig = after_orig[:brace_pos]
            arrow_m = re.match(r"\s*->", header_mask)
            if arrow_m:
                ret_slice_mask = header_mask[arrow_m.end() :]
                ret_slice_orig = header_orig[arrow_m.end() :]
                where_m = re.search(r"\bwhere\b", ret_slice_mask)
                ret_raw = ret_slice_orig[: where_m.start()].strip() if where_m else ret_slice_orig.strip()
                ret_ty = parse_rust_type(ret_raw, f"{loc} return")
                if ret_ty.kind == "result":
                    ret_ty = ret_ty.args[0]
            else:
                ret_ty = RustType(kind="unit")

            commands.setdefault(fn_name, []).append(
                CommandSig(js_name=fn_name, rust_name=fn_name, file=rel_path, line=ln, params=params, result=ret_ty)
            )
    return commands


def _is_injected_type(type_str: str) -> bool:
    t = type_str.strip()
    t = re.sub(r"^&\s*(?:'\w+\s*)?(?:mut\s+)?", "", t)
    t = re.sub(r"^(?:tauri::)?(?:ipc::)?", "", t)
    head = re.match(r"([A-Za-z_]\w*)", t)
    return bool(head and head.group(1) in INJECTED_RUST_TYPES)


def parse_generate_handler_entries(source: str, rel_path: str) -> list[tuple[str, str | None]]:
    """Returns `(fn_name, module_hint)` entries from `generate_handler![...]` outside tests."""
    masked = mask_rust(source, strip_cfg_test=True)
    matches = list(re.finditer(r"\b(?:tauri::)?generate_handler\s*!\s*\[", masked))
    if not matches:
        raise GenError(f"{rel_path}: no generate_handler![...] found")
    entries: list[tuple[str, str | None]] = []
    seen: set[str] = set()
    for m in matches:
        open_b = m.end() - 1
        close_b = find_matching(masked, open_b, "[", "]")
        if close_b < 0:
            raise GenError(f"{rel_path}:{line_of(source, m.start())}: unterminated generate_handler![")
        body = masked[open_b + 1 : close_b]
        for raw_entry in body.split(","):
            entry = re.sub(r"#\s*\[[^\]]*\]\s*", "", raw_entry.strip()).strip()
            if not entry:
                continue
            parts = [p.strip() for p in entry.split("::") if p.strip()]
            fn_name = parts[-1]
            mod_hint = parts[-2] if len(parts) >= 2 else None
            if not re.fullmatch(r"[A-Za-z_]\w*", fn_name):
                raise GenError(f"{rel_path}:{line_of(source, m.start())}: invalid handler entry `{entry}`")
            if fn_name not in seen:
                seen.add(fn_name)
                entries.append((fn_name, mod_hint))
    return entries


def parse_android_command_names(source: str, rel_path: str) -> list[str]:
    m = re.search(r"\bCOMMANDS\b[^=]*=\s*&?\s*\[", source)
    if not m:
        raise GenError(f"{rel_path}: COMMANDS constant not found")
    open_b = m.end() - 1
    close_b = find_matching(source, open_b, "[", "]")
    if close_b < 0:
        raise GenError(f"{rel_path}: unterminated COMMANDS list")
    return re.findall(r'"([A-Za-z0-9_]+)"', source[open_b + 1 : close_b])


# --- Type resolution & TS codegen --------------------------------------------------------------


class TypeResolver:
    def __init__(self, defs: list[TypeDef]) -> None:
        self.by_name: dict[str, list[TypeDef]] = {}
        for d in defs:
            self.by_name.setdefault(d.name, []).append(d)
        self.used_defs: dict[tuple[str, str], TypeDef] = {}  # (file, name) -> TypeDef
        self.used_external: set[str] = set()
        self.uses_channel: bool = False
        self.input_defs: set[tuple[str, str]] = set()
        self.output_defs: set[tuple[str, str]] = set()

    def resolve_def(self, name: str, from_file: str, module_hint: str | None, loc: str) -> TypeDef | None:
        if name in EXTERNAL_PROTOCOL_TYPES:
            self.used_external.add(name)
            return None
        candidates = self.by_name.get(name, [])
        if not candidates:
            raise GenError(f"{loc}: unknown DTO type `{name}` (referenced from {from_file})")
        if len(candidates) == 1:
            return candidates[0]
        # 1. Same file wins.
        same_file = [c for c in candidates if c.file == from_file]
        if len(same_file) == 1:
            return same_file[0]
        # 2. Module hint matches file stem or parent directory.
        if module_hint:
            hinted = [
                c
                for c in candidates
                if pathlib.PurePosixPath(c.file).stem == module_hint
                or module_hint in pathlib.PurePosixPath(c.file).parts
            ]
            if len(hinted) == 1:
                return hinted[0]
        # 3. Same parent directory wins.
        from_dir = pathlib.PurePosixPath(from_file).parent
        same_dir = [c for c in candidates if pathlib.PurePosixPath(c.file).parent == from_dir]
        if len(same_dir) == 1:
            return same_dir[0]
        opts = ", ".join(f"{c.file}:{c.line}" for c in candidates)
        raise GenError(f"{loc}: ambiguous DTO type `{name}` (candidates: {opts})")

    def visit_type(
        self, ty: RustType, from_file: str, loc: str, direction: str
    ) -> None:
        if ty.kind in ("unit", "prim", "json"):
            return
        if ty.kind == "channel":
            self.uses_channel = True
            for a in ty.args:
                self.visit_type(a, from_file, loc, direction)
            return
        if ty.kind in ("option", "vec", "set", "map", "tuple", "result"):
            for a in ty.args:
                self.visit_type(a, from_file, loc, direction)
            return
        if ty.kind == "named":
            d = self.resolve_def(ty.name, from_file, ty.module_hint, loc)
            if d is None:
                return
            key = (d.file, d.name)
            if direction == "in":
                self.input_defs.add(key)
            elif direction == "out":
                self.output_defs.add(key)
            already = key in self.used_defs
            if not already:
                self.used_defs[key] = d
                self._validate_def(d)
                self._visit_def_children(d, direction)
            elif direction == "in" and key not in self.input_defs:
                self.input_defs.add(key)
                self._visit_def_children(d, direction)
            elif direction == "out" and key not in self.output_defs:
                self.output_defs.add(key)
                self._visit_def_children(d, direction)
            return
        raise GenError(f"{loc}: unhandled RustType kind `{ty.kind}`")

    def _validate_def(self, d: TypeDef) -> None:
        for f in d.fields:
            if f.rust_name == "__gen_error__":
                raise GenError(f.json_name)
        for v in d.variants:
            if v.rust_name == "__gen_error__":
                raise GenError(v.json_name)
            for f in v.fields:
                if f.rust_name == "__gen_error__":
                    raise GenError(f.json_name)

    def _visit_def_children(self, d: TypeDef, direction: str) -> None:
        if d.kind == "struct":
            for f in d.fields:
                self.visit_type(f.ty, d.file, f.loc, direction)
        elif d.kind == "tuple_struct":
            for t in d.tuple_types:
                self.visit_type(t, d.file, f"{d.file}:{d.line}", direction)
        elif d.kind == "enum":
            for v in d.variants:
                for f in v.fields:
                    self.visit_type(f.ty, d.file, f.loc, direction)
        elif d.kind == "alias" and d.alias_target is not None:
            self.visit_type(d.alias_target, d.file, f"{d.file}:{d.line}", direction)

    def assign_ts_names(self) -> None:
        counts: dict[str, list[TypeDef]] = {}
        for d in self.used_defs.values():
            counts.setdefault(d.name, []).append(d)
        taken = set(RESERVED_TS_NAMES)
        for name in sorted(counts):
            group = sorted(counts[name], key=lambda d: d.file)
            if len(group) == 1 and name not in taken:
                group[0].ts_name = name
                taken.add(name)
            else:
                for d in group:
                    p = pathlib.PurePosixPath(d.file)
                    prefix = snake_to_pascal(p.stem if p.stem not in ("mod", "dto", "models") else p.parent.name)
                    candidate = f"{prefix}{name}"
                    if candidate in taken:
                        raise GenError(f"TypeScript name collision for `{candidate}` ({d.file}:{d.line})")
                    d.ts_name = candidate
                    taken.add(candidate)

    def format_ts_type(self, ty: RustType, from_file: str, loc: str) -> str:
        if ty.kind == "unit":
            return "void"
        if ty.kind == "prim":
            return ty.name
        if ty.kind == "json":
            return "unknown"
        if ty.kind == "channel":
            return f"Channel<{self.format_ts_type(ty.args[0], from_file, loc)}>"
        if ty.kind == "option":
            inner = self.format_ts_type(ty.args[0], from_file, loc)
            return "unknown" if inner == "unknown" else f"{inner} | null"
        if ty.kind in ("vec", "set"):
            inner = self.format_ts_type(ty.args[0], from_file, loc)
            if " | " in inner:
                return f"({inner})[]"
            return f"{inner}[]"
        if ty.kind == "map":
            k = self.format_ts_type(ty.args[0], from_file, loc)
            v = self.format_ts_type(ty.args[1], from_file, loc)
            return f"Record<{k}, {v}>"
        if ty.kind == "tuple":
            return "[" + ", ".join(self.format_ts_type(a, from_file, loc) for a in ty.args) + "]"
        if ty.kind == "named":
            if ty.name in EXTERNAL_PROTOCOL_TYPES:
                return ty.name
            d = self.resolve_def(ty.name, from_file, ty.module_hint, loc)
            assert d is not None
            return d.ts_name
        raise GenError(f"{loc}: cannot format RustType `{ty}`")


def _ts_prop_key(name: str) -> str:
    if re.fullmatch(r"[A-Za-z_$][\w$]*", name):
        return name
    return f"'{name}'"


def _emit_struct_fields(
    resolver: TypeResolver,
    fields: list[StructField],
    file: str,
    is_input: bool,
    is_output: bool,
    indent: str = "  ",
) -> list[str]:
    lines: list[str] = []
    for f in sorted(fields, key=lambda x: x.json_name):
        # Wire format for `Option<T>`:
        # - On output/shared DTOs with `skip_serializing_if = "Option::is_none"`, serde never emits
        #   `null` (it omits the key), matching `protocol.generated.ts` (`field?: T;`).
        # - Without `skip_serializing_if` on output, or on input-only DTOs, `null` is valid.
        if f.ty.kind == "option" and f.skip_serializing_if and is_output:
            inner_ts = resolver.format_ts_type(f.ty.args[0], file, f.loc)
            lines.append(f"{indent}{_ts_prop_key(f.json_name)}?: {inner_ts};")
            continue
        ts_ty = resolver.format_ts_type(f.ty, file, f.loc)
        opt = f.ty.kind == "option" or f.skip_serializing_if or (f.has_default and is_input and not is_output)
        q = "?" if opt else ""
        lines.append(f"{indent}{_ts_prop_key(f.json_name)}{q}: {ts_ty};")
    return lines


def _emit_typedef(resolver: TypeResolver, d: TypeDef) -> list[str]:
    key = (d.file, d.name)
    is_input = key in resolver.input_defs
    is_output = key in resolver.output_defs
    if d.kind == "alias":
        assert d.alias_target is not None
        return [f"export type {d.ts_name} = {resolver.format_ts_type(d.alias_target, d.file, f'{d.file}:{d.line}')};"]
    if d.kind == "unit_struct":
        return [f"export type {d.ts_name} = null;"]
    if d.kind == "tuple_struct":
        if len(d.tuple_types) == 1:
            inner = resolver.format_ts_type(d.tuple_types[0], d.file, f"{d.file}:{d.line}")
        else:
            inner = "[" + ", ".join(resolver.format_ts_type(t, d.file, f"{d.file}:{d.line}") for t in d.tuple_types) + "]"
        return [f"export type {d.ts_name} = {inner};"]
    if d.kind == "struct":
        if not d.fields:
            return [f"export type {d.ts_name} = Record<string, never>;"]
        out = [f"export interface {d.ts_name} {{"]
        out.extend(_emit_struct_fields(resolver, d.fields, d.file, is_input, is_output))
        out.append("}")
        return out
    if d.kind == "enum":
        if not d.variants:
            return [f"export type {d.ts_name} = never;"]
        if d.serde.tag is None:
            lits = [f"'{v.json_name}'" for v in d.variants]
            if len(lits) <= 4 and sum(len(x) for x in lits) < 80:
                return [f"export type {d.ts_name} = {' | '.join(lits)};"]
            out = [f"export type {d.ts_name} ="]
            for lit in lits:
                out.append(f"  | {lit}")
            out[-1] += ";"
            return out
        tag = d.serde.tag
        out = [f"export type {d.ts_name} ="]
        for v in d.variants:
            parts = [f"    {_ts_prop_key(tag)}: '{v.json_name}';"]
            parts.extend(_emit_struct_fields(resolver, v.fields, d.file, is_input, is_output, indent="    "))
            out.append("  | {")
            out.extend(parts)
            out.append("  }")
        out[-1] += ";"
        return out
    raise GenError(f"unsupported TypeDef kind `{d.kind}`")


# --- Generation entry point --------------------------------------------------------------------


def generate_from_sources(
    app_rs_files: dict[str, str],
    app_lib_rs_path: str,
    android_rs_files: dict[str, str],
    android_lib_rs_path: str,
    android_command_names_path: str,
    external_dto_sources: dict[str, str],
) -> tuple[str, dict[str, int]]:
    # 1. Parse registered commands
    app_entries = parse_generate_handler_entries(app_rs_files[app_lib_rs_path], app_lib_rs_path)
    app_cmd_defs = parse_commands_in_files(app_rs_files)
    resolved_cmds: list[CommandSig] = []

    for fn_name, mod_hint in app_entries:
        cands = app_cmd_defs.get(fn_name, [])
        if not cands:
            raise GenError(f"{app_lib_rs_path}: registered command `{fn_name}` has no #[tauri::command] definition")
        if len(cands) > 1 and mod_hint:
            narrowed = [
                c
                for c in cands
                if pathlib.PurePosixPath(c.file).stem == mod_hint
                or mod_hint in pathlib.PurePosixPath(c.file).parts
            ]
            if len(narrowed) == 1:
                cands = narrowed
        if len(cands) != 1:
            locs = ", ".join(f"{c.file}:{c.line}" for c in cands)
            raise GenError(f"registered command `{fn_name}` has ambiguous definitions: {locs}")
        resolved_cmds.append(cands[0])

    android_names = parse_android_command_names(
        android_rs_files[android_command_names_path], android_command_names_path
    )
    android_entries = parse_generate_handler_entries(android_rs_files[android_lib_rs_path], android_lib_rs_path)
    android_registered = {name for name, _ in android_entries}
    android_cmd_defs = parse_commands_in_files(android_rs_files)
    for name in android_names:
        if name not in android_registered:
            raise GenError(f"{android_command_names_path}: command `{name}` missing from {android_lib_rs_path} generate_handler!")
        cands = android_cmd_defs.get(name, [])
        if len(cands) != 1:
            locs = ", ".join(f"{c.file}:{c.line}" for c in cands) or "none"
            raise GenError(f"Android command `{name}` expected 1 #[tauri::command] definition, got: {locs}")
        src_sig = cands[0]
        resolved_cmds.append(
            CommandSig(
                js_name=f"plugin:brulion-android|{name}",
                rust_name=src_sig.rust_name,
                file=src_sig.file,
                line=src_sig.line,
                params=src_sig.params,
                result=src_sig.result,
            )
        )

    # 2. Collect all DTO definitions from src-tauri + android + the 2 external brulion-app-host files
    all_dto_files = {**app_rs_files, **android_rs_files, **external_dto_sources}
    defs = parse_type_defs(all_dto_files)
    resolver = TypeResolver(defs)

    # 3. Traverse every command's param and return types transitively
    for cmd in resolved_cmds:
        for p in cmd.params:
            resolver.visit_type(p.ty, cmd.file, p.loc, direction="in")
        resolver.visit_type(cmd.result, cmd.file, f"{cmd.file}:{cmd.line} (return of `{cmd.rust_name}`)", direction="out")

    resolver.assign_ts_names()

    # 4. Emit deterministic TypeScript
    lines: list[str] = [
        "// Generated by scripts/gen-tauri-commands.py from src-tauri's Rust #[tauri::command]",
        "// signatures and DTOs (docs/TAURI.md, \"The Tauri command contract\"). Do not edit:",
        "// change the Rust commands/DTOs and regenerate with",
        f"//   {REGEN_COMMAND}",
        "// (CI fails when this file differs from what the Rust sources produce.)",
        "",
    ]
    if resolver.uses_channel:
        lines.append("import type { Channel } from '@tauri-apps/api/core';")
    if resolver.used_external:
        ext_list = ", ".join(sorted(resolver.used_external))
        lines.append(f"import type {{ {ext_list} }} from './protocol.generated';")
    if resolver.uses_channel or resolver.used_external:
        lines.append("")

    for d in sorted(resolver.used_defs.values(), key=lambda x: x.ts_name):
        lines.extend(_emit_typedef(resolver, d))
        lines.append("")

    lines.append("export type TauriEmptyArgs = Record<string, never>;")
    lines.append("")
    lines.append("export interface TauriCommandMap {")
    for cmd in sorted(resolved_cmds, key=lambda c: c.js_name):
        res_ts = resolver.format_ts_type(cmd.result, cmd.file, f"{cmd.file}:{cmd.line}")
        if not cmd.params:
            args_ts = "TauriEmptyArgs"
        else:
            p_parts = []
            for p in sorted(cmd.params, key=lambda x: x.json_name):
                p_ts = resolver.format_ts_type(p.ty, cmd.file, p.loc)
                q = "?" if p.optional else ""
                p_parts.append(f"{_ts_prop_key(p.json_name)}{q}: {p_ts}")
            args_ts = "{ " + "; ".join(p_parts) + " }"
        lines.append(f"  {_ts_prop_key(cmd.js_name)}: {{ args: {args_ts}; result: {res_ts} }};")
    lines.append("}")
    lines.append("")
    lines.append("export type TauriCommandName = keyof TauriCommandMap;")
    lines.append("export type TauriCommandArgs<K extends TauriCommandName> = TauriCommandMap[K]['args'];")
    lines.append("export type TauriCommandResult<K extends TauriCommandName> = TauriCommandMap[K]['result'];")
    lines.append("")

    stats = {
        "app_commands": len(app_entries),
        "android_commands": len(android_names),
        "total_commands": len(resolved_cmds),
        "generated_dtos": len(resolver.used_defs),
        "external_dtos": len(resolver.used_external),
    }
    return "\n".join(lines), stats


def load_repo_files(root: pathlib.Path) -> tuple[dict[str, str], dict[str, str], dict[str, str]]:
    app_files = {
        str(fp.relative_to(root).as_posix()): fp.read_text(encoding="utf-8")
        for fp in sorted((root / "src-tauri/src").rglob("*.rs"))
    }
    android_files = {
        str(fp.relative_to(root).as_posix()): fp.read_text(encoding="utf-8")
        for fp in sorted((root / "src-tauri/plugins/brulion-android/src").rglob("*.rs"))
    }
    external_sources = {}
    for rel in sorted(set(EXTERNAL_DTO_FILES.values())):
        external_sources[rel] = (root / rel).read_text(encoding="utf-8")
    return app_files, android_files, external_sources


def generate_repo(root: pathlib.Path) -> tuple[str, dict[str, int]]:
    app_files, android_files, external_sources = load_repo_files(root)
    return generate_from_sources(
        app_rs_files=app_files,
        app_lib_rs_path="src-tauri/src/lib.rs",
        android_rs_files=android_files,
        android_lib_rs_path="src-tauri/plugins/brulion-android/src/lib.rs",
        android_command_names_path="src-tauri/plugins/brulion-android/src/command_names.rs",
        external_dto_sources=external_sources,
    )


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    check = False
    out_path: pathlib.Path | None = None
    for a in args:
        if a == "--check":
            check = True
        elif a in ("-h", "--help"):
            print(__doc__)
            return 0
        elif a.startswith("-"):
            print(f"unknown option: {a}", file=sys.stderr)
            return 2
        else:
            out_path = pathlib.Path(a)

    root = pathlib.Path(__file__).resolve().parents[1]
    target = out_path if out_path is not None else root / DEFAULT_OUTPUT
    try:
        content, stats = generate_repo(root)
    except GenError as exc:
        print(f"gen-tauri-commands: ERROR: {exc}", file=sys.stderr)
        return 1

    if check:
        current = target.read_text(encoding="utf-8") if target.exists() else ""
        if current != content:
            print(
                f"{target} differs from the Rust command signatures/DTOs; "
                f"regenerate it with `{REGEN_COMMAND}`",
                file=sys.stderr,
            )
            return 1
        print(
            f"gen-tauri-commands: up to date ({stats['app_commands']} app + "
            f"{stats['android_commands']} Android = {stats['total_commands']} commands, "
            f"{stats['generated_dtos']} DTOs, {stats['external_dtos']} imported DTOs)"
        )
        return 0

    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(content, encoding="utf-8")
    print(
        f"gen-tauri-commands: wrote {target} ({stats['app_commands']} app + "
        f"{stats['android_commands']} Android = {stats['total_commands']} commands, "
        f"{stats['generated_dtos']} DTOs, {stats['external_dtos']} imported DTOs)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
