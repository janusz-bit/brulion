#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Static recursion and stack-budget audit for Brulion's untrusted-input parser crates.

Brulion builds with `panic = "abort"` and parses untrusted notes, formulas, Dataview/Bases
queries, clipped HTML, and PDF byte streams. Unbounded direct or mutual recursion overflows the
thread stack and crashes the process immediately.

This zero-dependency Python 3 tool:
  1. Lexes Rust `.rs` files (skipping comments, strings, raw strings, char literals, and
     `#[cfg(test)]` items).
  2. Extracts non-test `fn` definitions (free functions, inherent/trait `impl` methods, and
     nested functions) and builds an intra-crate call graph including direct calls, `self.m()`,
     `Self::f` function-pointer references, constructor chains (`Type::new(...).run()`),
     callback references (`.map(f)`), and same-type enum/AST method calls (`child.eval()`).
  3. Finds all recursive cycles via iterative Tarjan strongly connected components (SCCs).
  4. Checks that every recursive SCC either:
       - enforces an explicit depth / nesting / stack / call-budget guard inside the SCC (or a
         1-hop guard helper such as `self.enter()` / `ctx.enter_call()`), OR
       - has every member explicitly recorded in `scripts/recursion-audit-allowlist.txt` with a
         non-empty boundedness justification.
  5. Reports stale/idle allowlist entries (missing functions, non-recursive functions, or
     entries whose SCC is already statically guarded).

Usage:
  scripts/recursion-audit.py --check
  scripts/recursion-audit.py --list
  scripts/recursion-audit.py --scan-dir path/to/src --allowlist path/to/allowlist.txt --check
"""
from __future__ import annotations

import argparse
import json
import pathlib
import re
import sys
from collections import defaultdict
from dataclasses import dataclass, field

DEFAULT_CRATES: tuple[str, ...] = (
    "brulion-markdown",
    "brulion-calc",
    "brulion-dataview",
    "brulion-clipper",
    "brulion-pdfoutline",
)
DEFAULT_ALLOWLIST_REL = "scripts/recursion-audit-allowlist.txt"

# Common Rust standard-library / trait method names that must not create false self-recursion
# edges when invoked on a non-`self` receiver (e.g. `vec.push()`, `iter.next()`, `s.parse()`).
STD_METHODS: frozenset[str] = frozenset(
    {
        "abs",
        "all",
        "and_then",
        "any",
        "append",
        "as_bytes",
        "as_mut",
        "as_ref",
        "as_str",
        "bytes",
        "capacity",
        "chars",
        "clamp",
        "clear",
        "clone",
        "cloned",
        "cmp",
        "collect",
        "concat",
        "contains",
        "copied",
        "count",
        "dedup",
        "default",
        "deref",
        "drain",
        "drop",
        "ends_with",
        "enumerate",
        "eq",
        "err",
        "expect",
        "extend",
        "filter",
        "filter_map",
        "find",
        "first",
        "flat_map",
        "flatten",
        "flush",
        "fmt",
        "fold",
        "from",
        "get",
        "hash",
        "index",
        "insert",
        "into",
        "into_iter",
        "is_ascii",
        "is_empty",
        "is_err",
        "is_none",
        "is_ok",
        "is_some",
        "iter",
        "join",
        "last",
        "len",
        "lines",
        "map",
        "max",
        "min",
        "ne",
        "new",
        "next",
        "next_back",
        "nth",
        "ok",
        "parse",
        "partial_cmp",
        "peek",
        "peekable",
        "pop",
        "position",
        "product",
        "push",
        "push_str",
        "read",
        "remove",
        "repeat",
        "replace",
        "reserve",
        "resize",
        "retain",
        "rev",
        "rfind",
        "rposition",
        "skip",
        "slice",
        "sort",
        "sort_by",
        "split",
        "split_at",
        "starts_with",
        "strip_prefix",
        "strip_suffix",
        "sum",
        "swap",
        "take",
        "to_lowercase",
        "to_owned",
        "to_string",
        "to_uppercase",
        "to_vec",
        "trim",
        "trim_end",
        "trim_start",
        "truncate",
        "try_from",
        "try_into",
        "unwrap",
        "unwrap_or",
        "with_capacity",
        "write",
        "zip",
    }
)

CALLBACK_METHODS: frozenset[str] = frozenset(
    {"map", "and_then", "filter_map", "flat_map", "map_or", "map_or_else", "or_else"}
)

GUARD_PARAM_RE = re.compile(
    r"^(?:max_)?(?:depth|nest|nesting|level|levels|budget|fuel|remaining|recursion(?:_depth)?|call_depth)$",
    re.IGNORECASE,
)
GUARD_FIELD_RE = re.compile(
    r"^(?:depth|nest|nesting|level|levels|stack|frames|loading|call_depth|recursion(?:_depth)?|budget|fuel)$",
    re.IGNORECASE,
)
GUARD_CONST_RE = re.compile(
    r"^MAX_[A-Z0-9_]*(?:DEPTH|NEST|NESTING|LEVEL|STACK|CALL|RECURS|LOADING)[A-Z0-9_]*$"
)
COMPARE_OPS: frozenset[str] = frozenset({"<", "<=", ">", ">=", "==", "!="})

Token = tuple[str, str, int]  # (kind, text, line)


@dataclass
class FunctionDef:
    qual_name: str
    crate: str
    rel_path: str
    module_name: str
    impl_type: str | None
    trait_name: str | None
    short_name: str
    line: int
    param_names: list[str]
    param_types: dict[str, str]
    body_tokens: list[Token]
    enclosing_fn: str | None = None
    nested_fns: dict[str, str] = field(default_factory=dict)


@dataclass
class SccReport:
    crate: str
    members: list[str]
    locations: dict[str, str]
    status: str  # "guarded" | "allowlisted" | "unguarded"
    evidence: list[str]


def tokenize_rust(src: str) -> list[Token]:
    """Tokenize Rust source, stripping line/block comments and string/char payloads."""
    tokens: list[Token] = []
    i = 0
    n = len(src)
    line = 1

    while i < n:
        ch = src[i]
        if ch == "\n":
            line += 1
            i += 1
            continue
        if ch.isspace():
            i += 1
            continue

        # Line comment `//...`
        if ch == "/" and i + 1 < n and src[i + 1] == "/":
            while i < n and src[i] != "\n":
                i += 1
            continue

        # Nested block comment `/* ... /* ... */ ... */`
        if ch == "/" and i + 1 < n and src[i + 1] == "*":
            depth = 1
            i += 2
            while i < n and depth > 0:
                if src[i] == "\n":
                    line += 1
                    i += 1
                elif src[i] == "/" and i + 1 < n and src[i + 1] == "*":
                    depth += 1
                    i += 2
                elif src[i] == "*" and i + 1 < n and src[i + 1] == "/":
                    depth -= 1
                    i += 2
                else:
                    i += 1
            continue

        # Raw strings: r"...", r#"..."#, br#"..."#, cr#"..."#
        if ch in ("r", "b", "c"):
            j = i
            if ch in ("b", "c") and j + 1 < n and src[j + 1] == "r":
                j += 1
            if src[j] == "r":
                k = j + 1
                hashes = 0
                while k < n and src[k] == "#":
                    hashes += 1
                    k += 1
                if k < n and src[k] == '"':
                    start_line = line
                    k += 1
                    end_seq = '"' + ("#" * hashes)
                    while k < n:
                        if src.startswith(end_seq, k):
                            k += len(end_seq)
                            break
                        if src[k] == "\n":
                            line += 1
                        k += 1
                    tokens.append(("STR", "", start_line))
                    i = k
                    continue

        # Normal, byte, or C string literal
        if ch == '"' or (ch in ("b", "c") and i + 1 < n and src[i + 1] == '"'):
            start_line = line
            i += 2 if ch != '"' else 1
            while i < n:
                if src[i] == "\\":
                    if i + 1 < n and src[i + 1] == "\n":
                        line += 1
                    i += 2
                    continue
                if src[i] == '"':
                    i += 1
                    break
                if src[i] == "\n":
                    line += 1
                i += 1
            tokens.append(("STR", "", start_line))
            continue

        # Byte character literal b'x'
        if ch == "b" and i + 1 < n and src[i + 1] == "'":
            start_line = line
            i += 2
            while i < n:
                if src[i] == "\\":
                    i += 2
                    continue
                if src[i] == "'":
                    i += 1
                    break
                i += 1
            tokens.append(("CHAR", "", start_line))
            continue

        # Character literal vs lifetime
        if ch == "'":
            if i + 1 < n and src[i + 1] == "\\":
                start_line = line
                i += 2
                while i < n and src[i] != "'":
                    if src[i] == "\n":
                        line += 1
                    i += 1
                if i < n:
                    i += 1
                tokens.append(("CHAR", "", start_line))
                continue
            if i + 2 < n and src[i + 2] == "'" and src[i + 1] != "\n":
                tokens.append(("CHAR", "", line))
                i += 3
                continue
            j = i + 1
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            tokens.append(("LIFE", src[i:j], line))
            i = j
            continue

        # Raw identifier `r#ident`
        if ch == "r" and i + 2 < n and src[i + 1] == "#" and (src[i + 2].isalpha() or src[i + 2] == "_"):
            j = i + 2
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            tokens.append(("IDENT", src[i + 2 : j], line))
            i = j
            continue

        # Identifier / keyword
        if ch.isalpha() or ch == "_":
            j = i + 1
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            tokens.append(("IDENT", src[i:j], line))
            i = j
            continue

        # Number literal
        if ch.isdigit():
            j = i + 1
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            tokens.append(("NUM", src[i:j], line))
            i = j
            continue

        # Two-character punctuation operators we care about
        two = src[i : i + 2]
        if two in ("::", "->", "=>", "<=", ">=", "==", "!=", "&&", "||"):
            tokens.append(("PUNCT", two, line))
            i += 2
            continue

        tokens.append(("PUNCT", ch, line))
        i += 1

    return tokens


def find_matching(tokens: list[Token], idx: int, open_ch: str, close_ch: str, limit: int | None = None) -> int:
    end = len(tokens) if limit is None else min(limit, len(tokens))
    depth = 0
    for j in range(idx, end):
        if tokens[j][0] == "PUNCT":
            if tokens[j][1] == open_ch:
                depth += 1
            elif tokens[j][1] == close_ch:
                depth -= 1
                if depth == 0:
                    return j
    return end - 1


def find_matching_backward(tokens: list[Token], idx: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    for j in range(idx, -1, -1):
        if tokens[j][0] == "PUNCT":
            if tokens[j][1] == close_ch:
                depth += 1
            elif tokens[j][1] == open_ch:
                depth -= 1
                if depth == 0:
                    return j
    return -1


def _extract_params(param_tokens: list[Token]) -> tuple[list[str], dict[str, str]]:
    """Extract top-level parameter names and base type names from `(...)` signature tokens."""
    names: list[str] = []
    types: dict[str, str] = {}
    depth = 0
    param_chunks: list[list[Token]] = []
    current: list[Token] = []
    for tok in param_tokens:
        if tok[0] == "PUNCT" and tok[1] in ("(", "[", "{", "<"):
            depth += 1
        elif tok[0] == "PUNCT" and tok[1] in (")", "]", "}", ">"):
            depth = max(0, depth - 1)
        if depth == 0 and tok[0] == "PUNCT" and tok[1] == ",":
            if current:
                param_chunks.append(current)
                current = []
        else:
            current.append(tok)
    if current:
        param_chunks.append(current)

    for chunk in param_chunks:
        colon_idx = next((idx for idx, t in enumerate(chunk) if t[0] == "PUNCT" and t[1] == ":"), None)
        lhs = chunk[:colon_idx] if colon_idx is not None else chunk
        param_name: str | None = None
        for tk, tv, _ in reversed(lhs):
            if tk == "IDENT" and tv not in ("mut", "ref", "self"):
                param_name = tv
                names.append(tv)
                break
        if param_name is not None and colon_idx is not None:
            rhs = chunk[colon_idx + 1 :]
            # Extract first capitalized type identifier outside `<...>` (skipping `&`, `mut`, `dyn`, lifetimes).
            ang = 0
            for tk, tv, _ in rhs:
                if tk == "PUNCT" and tv == "<":
                    ang += 1
                elif tk == "PUNCT" and tv == ">":
                    ang = max(0, ang - 1)
                elif ang == 0 and tk == "IDENT" and tv not in ("mut", "dyn", "impl", "ref", "crate", "self", "super"):
                    if tv and tv[0].isupper() and tv not in ("Option", "Result", "Box", "Rc", "Arc", "Vec"):
                        types[param_name] = tv
                        break
    return names, types


def _is_cfg_test_attr(attr_tokens: list[Token]) -> bool:
    compact = "".join(t[1] for t in attr_tokens)
    return (
        compact == "cfg(test)"
        or compact.startswith("cfg(all(test,")
        or ",test)" in compact
        or compact == "test"
    )


def _strip_nested_fn_bodies(tokens: list[Token], start: int, end: int) -> list[Token]:
    """Return tokens of a function body excluding inner `fn ... { ... }` bodies."""
    out: list[Token] = []
    i = start
    while i < end:
        if (
            tokens[i][0] == "IDENT"
            and tokens[i][1] == "fn"
            and i + 1 < end
            and tokens[i + 1][0] == "IDENT"
        ):
            j = i + 2
            if j < end and tokens[j][1] == "<":
                j = find_matching(tokens, j, "<", ">", end) + 1
            if j < end and tokens[j][1] == "(":
                p_end = find_matching(tokens, j, "(", ")", end)
                k = p_end + 1
                while k < end and tokens[k][1] not in ("{", ";"):
                    k += 1
                if k < end and tokens[k][1] == "{":
                    b_end = find_matching(tokens, k, "{", "}", end)
                    i = b_end + 1
                    continue
        out.append(tokens[i])
        i += 1
    return out


def parse_rust_file(crate: str, path: pathlib.Path, root: pathlib.Path) -> list[FunctionDef]:
    src = path.read_text(encoding="utf-8")
    tokens = tokenize_rust(src)
    try:
        rel_path = path.relative_to(root).as_posix()
    except ValueError:
        rel_path = path.as_posix()

    # Build module path from file location inside `src/`
    parts = path.with_suffix("").parts
    if "src" in parts:
        src_idx = len(parts) - 1 - parts[::-1].index("src")
        mod_parts = [p for p in parts[src_idx + 1 :] if p not in ("mod", "lib", "main")]
    else:
        mod_parts = [path.stem]
    mod_prefix = "::".join(mod_parts) if mod_parts else path.stem

    fns: list[FunctionDef] = []
    used_names: dict[str, int] = defaultdict(int)

    def unique_qual(base: str) -> str:
        count = used_names[base]
        used_names[base] = count + 1
        return base if count == 0 else f"{base}#{count + 1}"

    def walk(
        start: int,
        end: int,
        scope_stack: list[str],
        impl_type: str | None,
        trait_name: str | None,
        enclosing_fn: FunctionDef | None,
    ) -> None:
        i = start
        cfg_test = False
        while i < end:
            kind, val, ln = tokens[i]

            # Outer attribute `#[...]`
            if kind == "PUNCT" and val == "#" and i + 1 < end and tokens[i + 1][1] == "[":
                attr_end = find_matching(tokens, i + 1, "[", "]", end)
                if _is_cfg_test_attr(tokens[i + 2 : attr_end]):
                    cfg_test = True
                i = attr_end + 1
                continue

            # Inner attribute `#![...]`
            if (
                kind == "PUNCT"
                and val == "#"
                and i + 2 < end
                and tokens[i + 1][1] == "!"
                and tokens[i + 2][1] == "["
            ):
                attr_end = find_matching(tokens, i + 2, "[", "]", end)
                i = attr_end + 1
                continue

            # `mod name { ... }` or `mod name;`
            if kind == "IDENT" and val == "mod" and i + 1 < end and tokens[i + 1][0] == "IDENT":
                mname = tokens[i + 1][1]
                j = i + 2
                while j < end and tokens[j][1] not in ("{", ";"):
                    j += 1
                if j < end and tokens[j][1] == "{":
                    b_end = find_matching(tokens, j, "{", "}", end)
                    if not cfg_test:
                        walk(j + 1, b_end, scope_stack + [mname], None, None, None)
                    cfg_test = False
                    i = b_end + 1
                    continue
                cfg_test = False
                i = j + 1
                continue

            # `impl [generics] [Trait for] Type { ... }`
            if kind == "IDENT" and val == "impl":
                j = i + 1
                if j < end and tokens[j][1] == "<":
                    j = find_matching(tokens, j, "<", ">", end) + 1
                header_tokens: list[Token] = []
                while j < end and tokens[j][1] not in ("{", ";"):
                    if tokens[j][1] == "<":
                        j = find_matching(tokens, j, "<", ">", end) + 1
                        continue
                    header_tokens.append(tokens[j])
                    j += 1
                if j < end and tokens[j][1] == "{":
                    b_end = find_matching(tokens, j, "{", "}", end)
                    header_idents: list[str] = []
                    for tk, tv, _ in header_tokens:
                        if tk == "IDENT" and tv == "where":
                            break
                        if tk == "IDENT":
                            header_idents.append(tv)
                    if "for" in header_idents:
                        idx_for = header_idents.index("for")
                        t_trait = header_idents[idx_for - 1] if idx_for > 0 else None
                        t_type = header_idents[-1] if idx_for + 1 < len(header_idents) else None
                    else:
                        t_trait = None
                        t_type = header_idents[-1] if header_idents else None
                    if not cfg_test:
                        scope_next = scope_stack + ([t_type] if t_type else [])
                        walk(j + 1, b_end, scope_next, t_type, t_trait, None)
                    cfg_test = False
                    i = b_end + 1
                    continue
                cfg_test = False
                i = j + 1
                continue

            # `trait Name { ... }` — skip default/required bodies unless we want them?
            # Actually trait default methods can recurse too! Handle them cleanly.
            if kind == "IDENT" and val == "trait" and i + 1 < end and tokens[i + 1][0] == "IDENT":
                tname = tokens[i + 1][1]
                j = i + 2
                while j < end and tokens[j][1] not in ("{", ";"):
                    j += 1
                if j < end and tokens[j][1] == "{":
                    b_end = find_matching(tokens, j, "{", "}", end)
                    if not cfg_test:
                        walk(j + 1, b_end, scope_stack + [tname], tname, tname, None)
                    cfg_test = False
                    i = b_end + 1
                    continue
                cfg_test = False
                i = j + 1
                continue

            # `fn name<...>(params) ... { body }`
            if kind == "IDENT" and val == "fn" and i + 1 < end and tokens[i + 1][0] == "IDENT":
                fname = tokens[i + 1][1]
                fn_line = ln
                j = i + 2
                if j < end and tokens[j][1] == "<":
                    j = find_matching(tokens, j, "<", ">", end) + 1
                if j < end and tokens[j][1] == "(":
                    p_end = find_matching(tokens, j, "(", ")", end)
                    k = p_end + 1
                    while k < end and tokens[k][1] not in ("{", ";"):
                        k += 1
                    if k < end and tokens[k][1] == "{":
                        b_end = find_matching(tokens, k, "{", "}", end)
                        if not cfg_test:
                            base = "::".join([crate, mod_prefix] + scope_stack + [fname])
                            qname = unique_qual(base)
                            param_names, param_types = _extract_params(tokens[j + 1 : p_end])
                            own_body = _strip_nested_fn_bodies(tokens, k + 1, b_end)
                            fn_def = FunctionDef(
                                qual_name=qname,
                                crate=crate,
                                rel_path=rel_path,
                                module_name=path.stem,
                                impl_type=impl_type if enclosing_fn is None else None,
                                trait_name=trait_name if enclosing_fn is None else None,
                                short_name=fname,
                                line=fn_line,
                                param_names=param_names,
                                param_types=param_types,
                                body_tokens=own_body,
                                enclosing_fn=enclosing_fn.qual_name if enclosing_fn else None,
                            )
                            fns.append(fn_def)
                            if enclosing_fn is not None:
                                enclosing_fn.nested_fns[fname] = qname
                            walk(k + 1, b_end, scope_stack + [fname], impl_type, trait_name, fn_def)
                        cfg_test = False
                        i = b_end + 1
                        continue
                    cfg_test = False
                    i = k + 1
                    continue

            # Reset pending `#[cfg(test)]` after non-modifier items
            if kind == "PUNCT" and val == ";":
                cfg_test = False
            elif kind == "IDENT" and val in ("struct", "enum", "type", "const", "static", "use"):
                # Note: `const fn` should preserve `cfg_test`.
                if not (val == "const" and i + 1 < end and tokens[i + 1][1] == "fn"):
                    j = i + 1
                    while j < end and tokens[j][1] not in ("{", ";"):
                        j += 1
                    if j < end and tokens[j][1] == "{":
                        i = find_matching(tokens, j, "{", "}", end) + 1
                    else:
                        i = j + 1
                    cfg_test = False
                    continue

            i += 1

    walk(0, len(tokens), [], None, None, None)
    return fns


def _receiver_type_before_dot(body: list[Token], dot_idx: int) -> str | None:
    """Detect constructor-chain receiver `TypeName::func(...).method(...)`."""
    if dot_idx < 1:
        return None
    if body[dot_idx - 1][1] != ")":
        return None
    open_paren = find_matching_backward(body, dot_idx - 1, "(", ")")
    if open_paren < 3:
        return None
    # Expect `TypeName :: ctor (` (with optional `::<...>` turbofish)
    pos = open_paren - 1
    if pos >= 1 and body[pos][1] == ">":
        open_ang = find_matching_backward(body, pos, "<", ">")
        if open_ang >= 2 and body[open_ang - 1][1] == "::":
            pos = open_ang - 2
    if pos >= 2 and body[pos][0] == "IDENT" and body[pos - 1][1] == "::" and body[pos - 2][0] == "IDENT":
        cand = body[pos - 2][1]
        if cand and cand[0].isupper():
            return cand
    return None


def build_call_graph(fns: list[FunctionDef]) -> dict[str, set[str]]:
    """Build an intra-crate call graph `caller -> set[callee]`."""
    by_file_free: dict[tuple[str, str], list[str]] = defaultdict(list)
    by_crate_free: dict[str, list[FunctionDef]] = defaultdict(list)
    by_type_method: dict[tuple[str, str], list[str]] = defaultdict(list)
    by_file_type_method: dict[tuple[str, str, str], list[str]] = defaultdict(list)
    file_method_types: dict[tuple[str, str], set[str]] = defaultdict(set)
    by_module_free: dict[tuple[str, str], list[str]] = defaultdict(list)

    for fn in fns:
        if fn.enclosing_fn is not None:
            continue
        if fn.impl_type is not None:
            by_type_method[(fn.impl_type, fn.short_name)].append(fn.qual_name)
            by_file_type_method[(fn.rel_path, fn.impl_type, fn.short_name)].append(fn.qual_name)
            file_method_types[(fn.rel_path, fn.short_name)].add(fn.impl_type)
        else:
            by_file_free[(fn.rel_path, fn.short_name)].append(fn.qual_name)
            by_crate_free[fn.short_name].append(fn)
            by_module_free[(fn.module_name, fn.short_name)].append(fn.qual_name)

    adj: dict[str, set[str]] = {fn.qual_name: set() for fn in fns}
    fn_by_qual = {fn.qual_name: fn for fn in fns}

    for fn in fns:
        body = fn.body_tokens
        n = len(body)
        # Collect nested functions visible in this scope and parent scopes.
        visible_nested: dict[str, str] = dict(fn.nested_fns)
        parent_q = fn.enclosing_fn
        while parent_q is not None and parent_q in fn_by_qual:
            parent_fn = fn_by_qual[parent_q]
            for k, v in parent_fn.nested_fns.items():
                visible_nested.setdefault(k, v)
            parent_q = parent_fn.enclosing_fn

        for idx, (tk, tv, _) in enumerate(body):
            if tk != "IDENT":
                continue

            # Determine if this identifier is called (`ident(...)` or `ident::<...>(...)`)
            nxt = idx + 1
            if nxt < n and body[nxt][1] == "!" and nxt + 1 < n and body[nxt + 1][1] in ("(", "[", "{"):
                # Macro invocation, not a function call.
                continue
            if nxt < n and body[nxt][1] == "::" and nxt + 1 < n and body[nxt + 1][1] == "<":
                nxt = find_matching(body, nxt + 1, "<", ">") + 1
            is_call = nxt < n and body[nxt][1] == "("

            prev = body[idx - 1][1] if idx > 0 else None
            prev2 = body[idx - 2][1] if idx > 1 else None
            prev3 = body[idx - 3][1] if idx > 2 else None

            if prev == ".":
                if not is_call:
                    continue
                # 1) `self.method(...)`
                if prev2 == "self" and fn.impl_type is not None:
                    for target in by_type_method.get((fn.impl_type, tv), []):
                        adj[fn.qual_name].add(target)
                    continue
                # 2) Typed parameter call `ctx.enter_call(...)`
                if prev2 is not None and prev3 != "." and prev2 in fn.param_types:
                    ptype = fn.param_types[prev2]
                    for target in by_type_method.get((ptype, tv), []):
                        adj[fn.qual_name].add(target)
                    continue
                # 3) `TypeName::new(...).method(...)`
                ctor_type = _receiver_type_before_dot(body, idx - 1)
                if ctor_type is not None and (ctor_type, tv) in by_type_method:
                    for target in by_type_method[(ctor_type, tv)]:
                        adj[fn.qual_name].add(target)
                    continue
                # 4) Local variable `child.method(...)` (NOT `self.field.method(...)`) when
                #    `method` is uniquely defined on `fn.impl_type` in this file (avoids false
                #    edges such as `Logbook::running` calling `ClockEntry::running`).
                if (
                    fn.impl_type is not None
                    and prev2 is not None
                    and prev2 != "self"
                    and prev3 != "."
                    and tv not in STD_METHODS
                    and file_method_types.get((fn.rel_path, tv)) == {fn.impl_type}
                ):
                    for target in by_file_type_method[(fn.rel_path, fn.impl_type, tv)]:
                        adj[fn.qual_name].add(target)
                continue

            if prev == "::":
                # Handles both calls `Self::f(...)` and fn-pointer refs `Self::f`
                if prev2 == "Self" and fn.impl_type is not None:
                    for target in by_type_method.get((fn.impl_type, tv), []):
                        adj[fn.qual_name].add(target)
                elif prev2 is not None and (prev2, tv) in by_type_method:
                    for target in by_type_method[(prev2, tv)]:
                        adj[fn.qual_name].add(target)
                elif prev2 is not None and (prev2, tv) in by_module_free:
                    for target in by_module_free[(prev2, tv)]:
                        adj[fn.qual_name].add(target)
                continue

            # Unqualified direct call `foo(...)`
            if is_call:
                if tv in visible_nested:
                    adj[fn.qual_name].add(visible_nested[tv])
                elif (fn.rel_path, tv) in by_file_free:
                    for target in by_file_free[(fn.rel_path, tv)]:
                        adj[fn.qual_name].add(target)
                elif tv in by_crate_free:
                    for tf in by_crate_free[tv]:
                        adj[fn.qual_name].add(tf.qual_name)
                continue

            # Callback reference inside `.map(foo)` / `.and_then(foo)` etc.
            if (
                prev == "("
                and nxt < n
                and body[nxt][1] in (")", ",")
                and prev2 in CALLBACK_METHODS
                and prev3 == "."
            ):
                if tv in visible_nested:
                    adj[fn.qual_name].add(visible_nested[tv])
                elif (fn.rel_path, tv) in by_file_free:
                    for target in by_file_free[(fn.rel_path, tv)]:
                        adj[fn.qual_name].add(target)

    return adj


def tarjan_recursive_sccs(nodes: list[str], adj: dict[str, set[str]]) -> list[list[str]]:
    """Iterative Tarjan SCC algorithm; returns only recursive SCCs (size > 1 or self-loop)."""
    index_counter = 0
    indices: dict[str, int] = {}
    lowlink: dict[str, int] = {}
    tarjan_stack: list[str] = []
    on_stack: set[str] = set()
    sccs: list[list[str]] = []

    for root in sorted(nodes):
        if root in indices:
            continue
        # Call stack frames: (node, sorted_neighbors, next_neighbor_idx)
        call_stack: list[tuple[str, list[str], int]] = []
        indices[root] = lowlink[root] = index_counter
        index_counter += 1
        tarjan_stack.append(root)
        on_stack.add(root)
        call_stack.append((root, sorted(adj.get(root, set())), 0))

        while call_stack:
            v, neighbors, ni = call_stack[-1]
            if ni < len(neighbors):
                call_stack[-1] = (v, neighbors, ni + 1)
                w = neighbors[ni]
                if w not in indices:
                    indices[w] = lowlink[w] = index_counter
                    index_counter += 1
                    tarjan_stack.append(w)
                    on_stack.add(w)
                    call_stack.append((w, sorted(adj.get(w, set())), 0))
                elif w in on_stack:
                    lowlink[v] = min(lowlink[v], indices[w])
            else:
                call_stack.pop()
                if call_stack:
                    parent = call_stack[-1][0]
                    lowlink[parent] = min(lowlink[parent], lowlink[v])
                if lowlink[v] == indices[v]:
                    comp: list[str] = []
                    while True:
                        w = tarjan_stack.pop()
                        on_stack.remove(w)
                        comp.append(w)
                        if w == v:
                            break
                    if len(comp) > 1 or (len(comp) == 1 and comp[0] in adj.get(comp[0], set())):
                        sccs.append(sorted(comp))

    sccs.sort(key=lambda c: c[0])
    return sccs


def _find_guard_evidence(fn: FunctionDef) -> list[str]:
    """Return concrete guard evidence strings if `fn` checks a depth/nesting/stack bound."""
    evidence: list[str] = []
    guard_params = {
        p for p in fn.param_names if not p.startswith("_") and GUARD_PARAM_RE.match(p)
    }
    body = fn.body_tokens
    n = len(body)

    def has_compare_around(start_idx: int, end_idx: int) -> bool:
        # Check immediately left or right of an expression slice [start_idx..end_idx]
        # allowing simple arithmetic like `self.call_depth + levels > MAX_CALL_DEPTH`
        # or method calls like `self.frames.len() >= MAX_CALL_DEPTH`.
        right_lim = min(n, end_idx + 8)
        for k in range(end_idx, right_lim):
            tk, tv, _ = body[k]
            if tk == "PUNCT" and tv in (";", "{", "}", ","):
                break
            if tk == "PUNCT" and tv in COMPARE_OPS:
                return True
            if tk == "IDENT" and tv in ("checked_sub", "saturating_sub"):
                return True
        left_lim = max(0, start_idx - 6)
        for k in range(start_idx - 1, left_lim - 1, -1):
            tk, tv, _ = body[k]
            if tk == "PUNCT" and tv in (";", "{", "}", ","):
                break
            if tk == "PUNCT" and tv in COMPARE_OPS:
                return True
        return False

    for idx, (tk, tv, ln) in enumerate(body):
        if tk != "IDENT":
            continue

        # 1) Guard parameter checked against a bound (e.g. `depth > MAX_DEPTH`, `depth == 0`)
        if tv in guard_params:
            prev = body[idx - 1][1] if idx > 0 else None
            if prev not in (".", "::") and has_compare_around(idx, idx + 1):
                evidence.append(f"{fn.short_name}:{ln} param `{tv}` bound check")
                break

        # 2) `self.<guard_field>` checked against a bound (e.g. `self.nest < MAX_NEST`,
        #    `self.frames.len() >= MAX_CALL_DEPTH`, `self.call_depth + levels > MAX_CALL_DEPTH`)
        if (
            tv == "self"
            and idx + 2 < n
            and body[idx + 1][1] == "."
            and body[idx + 2][0] == "IDENT"
            and GUARD_FIELD_RE.match(body[idx + 2][1])
        ):
            field_name = body[idx + 2][1]
            if has_compare_around(idx, idx + 3):
                evidence.append(f"{fn.short_name}:{ln} field `self.{field_name}` bound check")
                break

        # 3) Explicit `MAX_*DEPTH/NESTING/STACK/CALL/LOADING` constant in a comparison
        if GUARD_CONST_RE.match(tv) and has_compare_around(idx, idx + 1):
            evidence.append(f"{fn.short_name}:{ln} constant `{tv}` bound check")
            break

    return evidence


def load_allowlist(path: pathlib.Path) -> tuple[dict[str, str], list[str]]:
    """Parse `scripts/recursion-audit-allowlist.txt` -> ({qual_name: reason}, errors)."""
    entries: dict[str, str] = {}
    errors: list[str] = []
    if not path.is_file():
        errors.append(f"{path}: allowlist file not found")
        return entries, errors

    for lineno, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            continue
        if "|" not in stripped:
            errors.append(
                f"{path}:{lineno}: malformed allowlist entry (expected `<function_id> | <reason>`): {stripped}"
            )
            continue
        fn_id, reason = (part.strip() for part in stripped.split("|", 1))
        if not fn_id:
            errors.append(f"{path}:{lineno}: empty function id in allowlist")
            continue
        if not reason:
            errors.append(f"{path}:{lineno}: missing boundedness reason for `{fn_id}`")
            continue
        if fn_id in entries:
            errors.append(f"{path}:{lineno}: duplicate allowlist entry for `{fn_id}`")
            continue
        entries[fn_id] = reason

    return entries, errors


def audit_directories(
    scan_targets: list[tuple[str, pathlib.Path]],
    root: pathlib.Path,
    allowlist_path: pathlib.Path | None,
) -> dict[str, object]:
    """Run recursion audit on `(crate_name, src_dir)` targets."""
    all_fns: list[FunctionDef] = []
    crate_fns: dict[str, list[FunctionDef]] = defaultdict(list)

    for crate, src_dir in scan_targets:
        if not src_dir.is_dir():
            continue
        for rs_file in sorted(src_dir.rglob("*.rs")):
            parsed = parse_rust_file(crate, rs_file, root)
            all_fns.extend(parsed)
            crate_fns[crate].extend(parsed)

    allowlist: dict[str, str] = {}
    allowlist_errors: list[str] = []
    if allowlist_path is not None:
        allowlist, allowlist_errors = load_allowlist(allowlist_path)

    fn_by_qual = {fn.qual_name: fn for fn in all_fns}
    reports: list[SccReport] = []
    used_allowlist: set[str] = set()

    for crate in sorted(crate_fns):
        cfns = crate_fns[crate]
        adj = build_call_graph(cfns)
        sccs = tarjan_recursive_sccs([f.qual_name for f in cfns], adj)

        for comp in sccs:
            locations = {q: f"{fn_by_qual[q].rel_path}:{fn_by_qual[q].line}" for q in comp}
            guard_hits: list[str] = []

            for q in comp:
                guard_hits.extend(_find_guard_evidence(fn_by_qual[q]))
                # Inspect 1-hop helper calls inside the same crate (e.g. `self.enter()`, `ctx.enter_call()`).
                for callee in sorted(adj.get(q, set())):
                    if callee in fn_by_qual and callee not in comp:
                        helper_hits = _find_guard_evidence(fn_by_qual[callee])
                        for hit in helper_hits:
                            guard_hits.append(f"via `{fn_by_qual[q].short_name}` -> {hit}")

            if guard_hits:
                reports.append(
                    SccReport(
                        crate=crate,
                        members=comp,
                        locations=locations,
                        status="guarded",
                        evidence=guard_hits,
                    )
                )
            elif all(q in allowlist for q in comp):
                for q in comp:
                    used_allowlist.add(q)
                reports.append(
                    SccReport(
                        crate=crate,
                        members=comp,
                        locations=locations,
                        status="allowlisted",
                        evidence=[f"{q}: {allowlist[q]}" for q in comp],
                    )
                )
            else:
                missing = [q for q in comp if q not in allowlist]
                reports.append(
                    SccReport(
                        crate=crate,
                        members=comp,
                        locations=locations,
                        status="unguarded",
                        evidence=[f"missing guard or allowlist entry for `{q}`" for q in missing],
                    )
                )

    stale_allowlist: list[str] = []
    for entry in sorted(allowlist):
        if entry not in used_allowlist:
            if entry not in fn_by_qual:
                stale_allowlist.append(f"{entry} (function no longer exists)")
            else:
                stale_allowlist.append(
                    f"{entry} (not in any unguarded recursive SCC — already non-recursive or guarded)"
                )

    unguarded = [r for r in reports if r.status == "unguarded"]
    ok = not unguarded and not stale_allowlist and not allowlist_errors
    return {
        "ok": ok,
        "functions_scanned": len(all_fns),
        "sccs": [
            {
                "crate": r.crate,
                "status": r.status,
                "members": r.members,
                "locations": r.locations,
                "evidence": r.evidence,
            }
            for r in reports
        ],
        "unguarded": [
            {
                "crate": r.crate,
                "members": r.members,
                "locations": r.locations,
                "evidence": r.evidence,
            }
            for r in unguarded
        ],
        "stale_allowlist": stale_allowlist,
        "allowlist_errors": allowlist_errors,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Static recursion and stack-budget auditor for Brulion Rust parser crates."
    )
    parser.add_argument(
        "--root",
        type=pathlib.Path,
        default=pathlib.Path(__file__).resolve().parent.parent,
        help="Repository root directory (defaults to parent of scripts/).",
    )
    parser.add_argument(
        "--crates",
        type=str,
        default=",".join(DEFAULT_CRATES),
        help="Comma-separated parser crate names under rust/crates/.",
    )
    parser.add_argument(
        "--scan-dir",
        action="append",
        default=[],
        help="Scan an explicit `crate=path` or `path` directory of `.rs` files (repeatable).",
    )
    parser.add_argument(
        "--allowlist",
        type=pathlib.Path,
        default=None,
        help="Path to audited allowlist file (defaults to <root>/scripts/recursion-audit-allowlist.txt).",
    )
    parser.add_argument(
        "--no-allowlist",
        action="store_true",
        help="Run without an allowlist file (all unguarded cycles fail).",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Check mode: exit 0 when clean, 1 on unguarded cycles or stale allowlist entries.",
    )
    parser.add_argument(
        "--list",
        action="store_true",
        help="Print every recursive SCC (guarded, allowlisted, and unguarded).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON output.",
    )
    args = parser.parse_args(argv)

    root = args.root.resolve()
    targets: list[tuple[str, pathlib.Path]] = []
    if args.scan_dir:
        for spec in args.scan_dir:
            if "=" in spec:
                crate_name, dir_str = spec.split("=", 1)
                targets.append((crate_name, pathlib.Path(dir_str).resolve()))
            else:
                dir_path = pathlib.Path(spec).resolve()
                targets.append((dir_path.name, dir_path))
    else:
        for crate_name in [c.strip() for c in args.crates.split(",") if c.strip()]:
            targets.append((crate_name, root / "rust" / "crates" / crate_name / "src"))

    allowlist_path: pathlib.Path | None
    if args.no_allowlist:
        allowlist_path = None
    elif args.allowlist is not None:
        allowlist_path = args.allowlist.resolve()
    else:
        allowlist_path = root / DEFAULT_ALLOWLIST_REL

    result = audit_directories(targets, root, allowlist_path)

    if args.json:
        print(json.dumps(result, indent=2, ensure_ascii=False))
        return 0 if result["ok"] else 1

    sccs = result["sccs"]
    assert isinstance(sccs, list)
    if args.list:
        print(f"Scanned {result['functions_scanned']} non-test functions across {len(targets)} target(s).")
        for scc in sccs:
            print(f"[{scc['status'].upper()}] ({scc['crate']}, {len(scc['members'])} fn):")
            for m in scc["members"]:
                print(f"  - {m} ({scc['locations'][m]})")
            for ev in scc["evidence"][:3]:
                print(f"    evidence: {ev}")

    for err in result["allowlist_errors"]:
        print(f"ALLOWLIST ERROR: {err}", file=sys.stderr)

    for scc in result["unguarded"]:
        print(f"UNGUARDED RECURSION ({scc['crate']}):", file=sys.stderr)
        for m in scc["members"]:
            print(f"  - {m} ({scc['locations'][m]})", file=sys.stderr)

    for stale in result["stale_allowlist"]:
        print(f"STALE ALLOWLIST ENTRY: {stale}", file=sys.stderr)

    if result["ok"]:
        guarded_n = sum(1 for s in sccs if s["status"] == "guarded")
        allow_n = sum(1 for s in sccs if s["status"] == "allowlisted")
        print(
            f"recursion-audit: OK ({result['functions_scanned']} functions, "
            f"{guarded_n} guarded SCCs, {allow_n} allowlisted SCCs, 0 unguarded, 0 stale)"
        )
        return 0

    return 1


if __name__ == "__main__":
    sys.exit(main())
