#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Synchronize and validate Brulion's canonical SemVer (X.Y.Z) across all manifests and lockfiles.

Managed files (6 manifests + 5 lockfiles):
  1. rust/Cargo.toml            [workspace.package] version = "X.Y.Z" (canonical source)
     rust/Cargo.lock            local `brulion*` [[package]] entries (no `source =`)
  2. src-tauri/Cargo.toml       [package] version = "X.Y.Z"
     src-tauri/Cargo.lock       local `brulion` / `brulion-*` [[package]] entries
                                (leaves `tauri-plugin-brulion-android` at 0.1.0)
  3. src-tauri/tauri.conf.json  top-level `"version": "X.Y.Z"`
  4. src-wasm/Cargo.toml        [package] version = "X.Y.Z"
     src-wasm/Cargo.lock        local `brulion-wasm` / `brulion-*` [[package]] entries
  5. plugins/Cargo.toml         [workspace.package] version = "X.Y.Z"
     plugins/Cargo.lock         the workspace members that take that version
                                (`version.workspace = true` in plugins/<member>/Cargo.toml;
                                registry packages and members with their own version stay)
  6. web/package.json           top-level `"version": "X.Y.Z"`
     web/package-lock.json      top-level `"version"` and `packages[""].version`

Not managed, but derived from plugins/Cargo.{toml,lock}: the built-in WASM plugins' manifest
rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256 records the SHA-256 of both files. After
`--set` changed them, run scripts/build-wasm-plugins.sh and commit its output, or the
`builtin_freshness` test of `brulion-wasm-plugins` fails (scripts/release.sh does both).
"""

from __future__ import annotations

import argparse
import json
import os
import posixpath
import re
import subprocess
import sys
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python < 3.11 fallback
    tomllib = None  # type: ignore[assignment]

SEMVER_RE = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")

MANAGED_FILES: tuple[str, ...] = (
    "rust/Cargo.toml",
    "rust/Cargo.lock",
    "src-tauri/Cargo.toml",
    "src-tauri/Cargo.lock",
    "src-tauri/tauri.conf.json",
    "src-wasm/Cargo.toml",
    "src-wasm/Cargo.lock",
    "plugins/Cargo.toml",
    "plugins/Cargo.lock",
    "web/package.json",
    "web/package-lock.json",
)

PLUGINS_TOML = "plugins/Cargo.toml"
PLUGINS_LOCK = "plugins/Cargo.lock"
# What scripts/build-wasm-plugins.sh derives from the plugins/ workspace (see the module docstring).
PLUGINS_SOURCE_MANIFEST = "rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256"

TOML_SECTION_RE = re.compile(r"^[ \t]*\[([^\]]+)\][ \t]*(?:#.*)?$")
TOML_VERSION_RE = re.compile(r'^([ \t]*version[ \t]*=[ \t]*")([^"]+)(".*)$')

CARGO_LOCK_SPLIT_RE = re.compile(r"(?=^\[\[package\]\][ \t]*\r?$)", re.MULTILINE)
CARGO_LOCK_NAME_RE = re.compile(r'^name[ \t]*=[ \t]*"([^"]+)"[ \t]*\r?$', re.MULTILINE)
CARGO_LOCK_VERSION_RE = re.compile(r'^([ \t]*version[ \t]*=[ \t]*")([^"]+)(")', re.MULTILINE)
CARGO_LOCK_SOURCE_RE = re.compile(r"^source[ \t]*=", re.MULTILINE)
CARGO_LOCK_DEPS_RE = re.compile(
    r"^(dependencies[ \t]*=[ \t]*\[)(.*?)(\])", re.MULTILINE | re.DOTALL
)
CARGO_LOCK_DEP_ENTRY_RE = re.compile(r'"([A-Za-z0-9_-]+) ([^" ()]+)"')

JSON_TOKEN_RE = re.compile(
    r'\s*(?:("(?:\\.|[^"\\])*")|([{\[\]}:,])|(-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?|true|false|null))'
)


def is_tracked_local_crate(name: str) -> bool:
    """Return True for local Cargo packages whose version tracks the canonical release version."""
    return name == "brulion" or name == "brulion-wasm" or name.startswith("brulion-")


def is_path_package(name: str) -> bool:
    """Every lockfile package without a `source =` (the caller filters on that)."""
    return True


def validate_semver(version: str) -> str:
    if not SEMVER_RE.match(version):
        raise ValueError(
            f"invalid SemVer '{version}': expected canonical X.Y.Z without prefix or suffix"
        )
    return version


class SourceReader:
    """Reads managed files either from a filesystem root or from a git commit/ref."""

    def __init__(self, root: Path, git_ref: str | None = None) -> None:
        self.root = root
        self.git_ref = git_ref

    def read_text(self, rel_path: str) -> str:
        if self.git_ref is not None:
            proc = subprocess.run(
                ["git", "-C", str(self.root), "show", f"{self.git_ref}:{rel_path}"],
                capture_output=True,
                check=False,
            )
            if proc.returncode != 0:
                stderr = proc.stderr.decode("utf-8", errors="replace").strip()
                raise FileNotFoundError(
                    f"cannot read {self.git_ref}:{rel_path}: {stderr or 'git show failed'}"
                )
            return proc.stdout.decode("utf-8")

        path = self.root / rel_path
        with path.open("r", encoding="utf-8", newline="") as fh:
            return fh.read()

    def write_text(self, rel_path: str, content: str) -> bool:
        if self.git_ref is not None:
            raise RuntimeError("cannot write files when --git-ref is set")
        path = self.root / rel_path
        old = self.read_text(rel_path)
        if old == content:
            return False
        tmp_path = path.with_name(f".{path.name}.sync-versions.tmp.{os.getpid()}")
        try:
            with tmp_path.open("w", encoding="utf-8", newline="") as fh:
                fh.write(content)
            os.replace(tmp_path, path)
        except BaseException:
            try:
                tmp_path.unlink(missing_ok=True)
            except OSError:
                pass
            raise
        return True


# --- File-format readers & surgical updaters -----------------------------------------------------


def _toml_section_version(
    text: str, section: str, rel_path: str, new_version: str | None = None
) -> tuple[str, str]:
    lines = text.splitlines(keepends=True)
    in_section = False
    found_version: str | None = None
    replaced = False

    for idx, line in enumerate(lines):
        stripped = line.rstrip("\r\n")
        sec = TOML_SECTION_RE.match(stripped)
        if sec:
            in_section = sec.group(1).strip() == section
            continue
        if in_section:
            m = TOML_VERSION_RE.match(stripped)
            if m:
                if found_version is not None:
                    raise ValueError(f"{rel_path}: duplicate version key in [{section}]")
                found_version = m.group(2)
                if new_version is not None:
                    ending = line[len(stripped) :]
                    lines[idx] = f"{m.group(1)}{new_version}{m.group(3)}{ending}"
                    replaced = True

    if found_version is None:
        raise ValueError(f"{rel_path}: no version = \"...\" found under [{section}]")

    updated = "".join(lines)
    if new_version is not None:
        if not replaced:
            raise ValueError(f"{rel_path}: failed to update version under [{section}]")
        if tomllib is not None:
            parsed = tomllib.loads(updated)
            cursor: object = parsed
            for part in section.split("."):
                if not isinstance(cursor, dict) or part not in cursor:
                    raise ValueError(f"{rel_path}: section [{section}] missing after update")
                cursor = cursor[part]
            if not isinstance(cursor, dict) or cursor.get("version") != new_version:
                raise ValueError(f"{rel_path}: TOML verification failed for [{section}].version")

    return found_version, updated


def read_toml_version(text: str, section: str, rel_path: str) -> str:
    version, _ = _toml_section_version(text, section, rel_path)
    return version


def update_toml_version(text: str, section: str, rel_path: str, new_version: str) -> str:
    _, updated = _toml_section_version(text, section, rel_path, new_version=new_version)
    return updated


def _tokenize_json(text: str) -> list[tuple[str, str, int, int]]:
    tokens: list[tuple[str, str, int, int]] = []
    pos = 0
    length = len(text)
    while pos < length:
        match = JSON_TOKEN_RE.match(text, pos)
        if not match:
            if text[pos:].strip() == "":
                break
            raise ValueError(f"unexpected JSON token near offset {pos}")
        if match.group(1) is not None:
            tokens.append(("STR", match.group(1), match.start(1), match.end(1)))
        elif match.group(2) is not None:
            tokens.append(("PUNC", match.group(2), match.start(2), match.end(2)))
        else:
            tokens.append(("LIT", match.group(3), match.start(3), match.end(3)))
        pos = match.end()
    return tokens


def _find_json_string_spans(
    text: str, target_paths: set[tuple[str, ...]]
) -> dict[tuple[str, ...], tuple[int, int]]:
    tokens = _tokenize_json(text)
    n = len(tokens)
    idx = 0
    spans: dict[tuple[str, ...], tuple[int, int]] = {}

    prefixes: set[tuple[str, ...]] = {()}
    for path in target_paths:
        for depth in range(len(path)):
            prefixes.add(path[:depth])

    def skip_value() -> None:
        nonlocal idx
        if idx >= n:
            raise ValueError("unexpected end of JSON while skipping value")
        kind, val, _, _ = tokens[idx]
        if kind == "PUNC" and val in ("{", "["):
            depth = 0
            while idx < n:
                k, v, _, _ = tokens[idx]
                idx += 1
                if k == "PUNC":
                    if v in ("{", "["):
                        depth += 1
                    elif v in ("}", "]"):
                        depth -= 1
                        if depth == 0:
                            return
            raise ValueError("unterminated JSON container")
        idx += 1

    def parse_object(path: tuple[str, ...]) -> None:
        nonlocal idx
        if idx >= n or tokens[idx][:2] != ("PUNC", "{"):
            raise ValueError(f"expected JSON object at path {path!r}")
        idx += 1
        if idx < n and tokens[idx][:2] == ("PUNC", "}"):
            idx += 1
            return
        while idx < n:
            kind, raw_key, _, _ = tokens[idx]
            if kind != "STR":
                raise ValueError(f"expected JSON object key at path {path!r}")
            key = json.loads(raw_key)
            idx += 1
            if idx >= n or tokens[idx][:2] != ("PUNC", ":"):
                raise ValueError(f"expected ':' after key {key!r}")
            idx += 1
            child_path = path + (key,)
            if child_path in target_paths:
                vk, _, start, end = tokens[idx]
                if vk != "STR":
                    raise ValueError(f"JSON path {child_path!r} is not a string")
                spans[child_path] = (start, end)
                idx += 1
            elif child_path in prefixes and idx < n and tokens[idx][:2] == ("PUNC", "{"):
                parse_object(child_path)
            else:
                skip_value()
            if idx >= n:
                raise ValueError(f"unterminated JSON object at path {path!r}")
            if tokens[idx][:2] == ("PUNC", ","):
                idx += 1
                continue
            if tokens[idx][:2] == ("PUNC", "}"):
                idx += 1
                return
            raise ValueError(f"expected ',' or '}}' in JSON object at path {path!r}")

    parse_object(())
    return spans


def read_json_paths(text: str, paths: tuple[tuple[str, ...], ...], rel_path: str) -> dict[tuple[str, ...], str]:
    data = json.loads(text)
    result: dict[tuple[str, ...], str] = {}
    for path in paths:
        cursor: object = data
        for key in path:
            if not isinstance(cursor, dict) or key not in cursor:
                raise ValueError(f"{rel_path}: missing JSON path {'.'.join(repr(k) for k in path)}")
            cursor = cursor[key]
        if not isinstance(cursor, str):
            raise ValueError(f"{rel_path}: JSON path {path!r} is not a string")
        result[path] = cursor
    return result


def update_json_paths(
    text: str, paths: tuple[tuple[str, ...], ...], rel_path: str, new_version: str
) -> str:
    # Validate syntax and presence before tokenizing.
    read_json_paths(text, paths, rel_path)
    target_set = set(paths)
    spans = _find_json_string_spans(text, target_set)
    missing = target_set - set(spans)
    if missing:
        raise ValueError(f"{rel_path}: could not locate JSON span(s) for {sorted(missing)}")

    replacement = json.dumps(new_version)
    updated = text
    for _, (start, end) in sorted(spans.items(), key=lambda item: item[1][0], reverse=True):
        updated = updated[:start] + replacement + updated[end:]

    verified = read_json_paths(updated, paths, rel_path)
    for path in paths:
        if verified[path] != new_version:
            raise ValueError(f"{rel_path}: JSON verification failed for {path!r}")
    return updated


@dataclass
class CargoLockReport:
    local_versions: dict[str, str]
    dep_mismatches: list[tuple[str, str, str]]  # (owner_pkg, dep_name, dep_ver)
    untouched_local: dict[str, str]


def inspect_cargo_lock(
    text: str,
    rel_path: str,
    expected_version: str | None = None,
    is_tracked: Callable[[str], bool] = is_tracked_local_crate,
) -> CargoLockReport:
    segments = CARGO_LOCK_SPLIT_RE.split(text)
    local_versions: dict[str, str] = {}
    untouched_local: dict[str, str] = {}
    parsed_blocks: list[tuple[str, str]] = []

    for seg in segments:
        if not seg.startswith("[[package]]"):
            continue
        m_name = CARGO_LOCK_NAME_RE.search(seg)
        m_ver = CARGO_LOCK_VERSION_RE.search(seg)
        if not m_name or not m_ver:
            continue
        name = m_name.group(1)
        ver = m_ver.group(2)
        parsed_blocks.append((name, seg))
        has_source = bool(CARGO_LOCK_SOURCE_RE.search(seg))
        if not has_source:
            if is_tracked(name):
                local_versions[name] = ver
            else:
                untouched_local[name] = ver

    if not local_versions:
        raise ValueError(f"{rel_path}: no tracked local [[package]] entries found")

    tracked_names = set(local_versions)
    dep_mismatches: list[tuple[str, str, str]] = []
    if expected_version is not None:
        for owner, seg in parsed_blocks:
            for dep_block in CARGO_LOCK_DEPS_RE.finditer(seg):
                for entry in CARGO_LOCK_DEP_ENTRY_RE.finditer(dep_block.group(2)):
                    dep_name, dep_ver = entry.group(1), entry.group(2)
                    if dep_name in tracked_names and dep_ver != expected_version:
                        dep_mismatches.append((owner, dep_name, dep_ver))

    return CargoLockReport(
        local_versions=local_versions,
        dep_mismatches=dep_mismatches,
        untouched_local=untouched_local,
    )


def update_cargo_lock(
    text: str,
    rel_path: str,
    new_version: str,
    is_tracked: Callable[[str], bool] = is_tracked_local_crate,
) -> tuple[str, int]:
    report = inspect_cargo_lock(text, rel_path, is_tracked=is_tracked)
    tracked_names = set(report.local_versions)
    segments = CARGO_LOCK_SPLIT_RE.split(text)
    updated_segments: list[str] = []
    updated_pkgs = 0

    def rewrite_deps(match: re.Match[str]) -> str:
        body = match.group(2)

        def repl_entry(entry: re.Match[str]) -> str:
            dep_name = entry.group(1)
            if dep_name in tracked_names:
                return f'"{dep_name} {new_version}"'
            return entry.group(0)

        return match.group(1) + CARGO_LOCK_DEP_ENTRY_RE.sub(repl_entry, body) + match.group(3)

    for seg in segments:
        if not seg.startswith("[[package]]"):
            updated_segments.append(seg)
            continue
        m_name = CARGO_LOCK_NAME_RE.search(seg)
        has_source = bool(CARGO_LOCK_SOURCE_RE.search(seg))
        new_seg = seg
        if m_name and not has_source and is_tracked(m_name.group(1)):
            new_seg, count = CARGO_LOCK_VERSION_RE.subn(
                rf"\g<1>{new_version}\g<3>", new_seg, count=1
            )
            if count != 1:
                raise ValueError(
                    f"{rel_path}: failed to update version for local package {m_name.group(1)}"
                )
            updated_pkgs += 1
        new_seg = CARGO_LOCK_DEPS_RE.sub(rewrite_deps, new_seg)
        updated_segments.append(new_seg)

    updated = "".join(updated_segments)
    if tomllib is not None:
        tomllib.loads(updated)
    return updated, updated_pkgs


# --- The plugins/ workspace ----------------------------------------------------------------------


def plugins_member_names(reader: SourceReader) -> frozenset[str] | None:
    """Names of the plugins/ workspace members whose version is the workspace's.

    These are the packages of plugins/Cargo.lock that follow [workspace.package].version: the
    members listed in plugins/Cargo.toml whose own manifest says `version.workspace = true`. A
    member with a version of its own, a path package outside the workspace and every registry
    package keep theirs. Returns None without tomllib (Python < 3.11): the lockfile's packages
    without a `source =` are then taken as the members.
    """
    if tomllib is None:
        return None
    workspace = tomllib.loads(reader.read_text(PLUGINS_TOML)).get("workspace")
    members = workspace.get("members") if isinstance(workspace, dict) else None
    if not isinstance(members, list) or not members:
        raise ValueError(f"{PLUGINS_TOML}: no [workspace] members = [...] found")
    names: set[str] = set()
    for member in members:
        if not isinstance(member, str) or not member or any(ch in member for ch in "*?["):
            raise ValueError(
                f"{PLUGINS_TOML}: [workspace] members entry {member!r} is not a plain directory"
                " (glob patterns are not supported)"
            )
        member_toml = posixpath.normpath(f"plugins/{member}/Cargo.toml")
        package = tomllib.loads(reader.read_text(member_toml)).get("package")
        if not isinstance(package, dict) or not isinstance(package.get("name"), str):
            raise ValueError(f"{member_toml}: no [package] name found")
        version = package.get("version")
        if isinstance(version, dict) and version.get("workspace") is True:
            names.add(package["name"])
    if not names:
        raise ValueError(f"{PLUGINS_TOML}: no member takes its version from [workspace.package]")
    return frozenset(names)


def plugins_lock_tracker(members: frozenset[str] | None) -> Callable[[str], bool]:
    return is_path_package if members is None else members.__contains__


def plugins_members_missing(members: frozenset[str] | None, lock_text: str) -> list[str]:
    """Members the lockfile has no path package for (a lockfile older than the workspace)."""
    if members is None:
        return []
    report = inspect_cargo_lock(lock_text, PLUGINS_LOCK, is_tracked=plugins_lock_tracker(members))
    return sorted(members - set(report.local_versions))


# --- Check & set orchestration -------------------------------------------------------------------


@dataclass
class CheckRow:
    path: str
    kind: str
    found: str
    ok: bool
    detail: str = ""


def run_check(reader: SourceReader, expected: str | None = None, quiet: bool = False) -> int:
    rust_toml_version = read_toml_version(
        reader.read_text("rust/Cargo.toml"), "workspace.package", "rust/Cargo.toml"
    )
    canonical = (
        validate_semver(expected) if expected is not None else validate_semver(rust_toml_version)
    )

    rows: list[CheckRow] = []

    rows.append(
        CheckRow(
            path="rust/Cargo.toml",
            kind="manifest",
            found=rust_toml_version,
            ok=(rust_toml_version == canonical),
        )
    )

    for rel_path, section in (
        ("src-tauri/Cargo.toml", "package"),
        ("src-wasm/Cargo.toml", "package"),
        (PLUGINS_TOML, "workspace.package"),
    ):
        ver = read_toml_version(reader.read_text(rel_path), section, rel_path)
        rows.append(
            CheckRow(
                path=rel_path,
                kind="manifest",
                found=ver,
                ok=(ver == canonical),
            )
        )

    tauri_conf_ver = read_json_paths(
        reader.read_text("src-tauri/tauri.conf.json"),
        (("version",),),
        "src-tauri/tauri.conf.json",
    )[("version",)]
    rows.append(
        CheckRow(
            path="src-tauri/tauri.conf.json",
            kind="manifest",
            found=tauri_conf_ver,
            ok=(tauri_conf_ver == canonical),
        )
    )

    web_pkg_ver = read_json_paths(
        reader.read_text("web/package.json"),
        (("version",),),
        "web/package.json",
    )[("version",)]
    rows.append(
        CheckRow(
            path="web/package.json",
            kind="manifest",
            found=web_pkg_ver,
            ok=(web_pkg_ver == canonical),
        )
    )

    plugins_members = plugins_member_names(reader)
    for rel_path, is_tracked in (
        ("rust/Cargo.lock", is_tracked_local_crate),
        ("src-tauri/Cargo.lock", is_tracked_local_crate),
        ("src-wasm/Cargo.lock", is_tracked_local_crate),
        (PLUGINS_LOCK, plugins_lock_tracker(plugins_members)),
    ):
        lock_text = reader.read_text(rel_path)
        report = inspect_cargo_lock(
            lock_text, rel_path, expected_version=canonical, is_tracked=is_tracked
        )
        distinct = sorted(set(report.local_versions.values()))
        count = len(report.local_versions)
        mismatched_pkgs = [
            f"{name}={ver}"
            for name, ver in sorted(report.local_versions.items())
            if ver != canonical
        ]
        missing = plugins_members_missing(plugins_members, lock_text) if rel_path == PLUGINS_LOCK else []
        ok = (len(mismatched_pkgs) == 0) and (len(report.dep_mismatches) == 0) and not missing
        found_str = (
            f"{distinct[0]} ({count} local)"
            if len(distinct) == 1
            else f"{','.join(distinct)} ({count} local)"
        )
        details: list[str] = []
        if mismatched_pkgs:
            preview = ", ".join(mismatched_pkgs[:3])
            if len(mismatched_pkgs) > 3:
                preview += f", +{len(mismatched_pkgs) - 3} more"
            details.append(preview)
        if report.dep_mismatches:
            dep_preview = ", ".join(
                f"{owner}->{dep} {ver}" for owner, dep, ver in report.dep_mismatches[:3]
            )
            details.append(f"deps: {dep_preview}")
        if missing:
            details.append(f"not in the lockfile: {', '.join(missing)}")
        rows.append(
            CheckRow(
                path=rel_path,
                kind="lockfile",
                found=found_str,
                ok=ok,
                detail="; ".join(details),
            )
        )

    lock_paths = (("version",), ("packages", "", "version"))
    npm_lock_vals = read_json_paths(
        reader.read_text("web/package-lock.json"), lock_paths, "web/package-lock.json"
    )
    root_ver = npm_lock_vals[("version",)]
    pkg_root_ver = npm_lock_vals[("packages", "", "version")]
    if root_ver == pkg_root_ver:
        npm_found = f'{root_ver} (root + packages[""])'
    else:
        npm_found = f'root={root_ver}, packages[""]={pkg_root_ver}'
    rows.append(
        CheckRow(
            path="web/package-lock.json",
            kind="lockfile",
            found=npm_found,
            ok=(root_ver == canonical and pkg_root_ver == canonical),
        )
    )

    # Order rows to match MANAGED_FILES consistently.
    order = {path: idx for idx, path in enumerate(MANAGED_FILES)}
    rows.sort(key=lambda r: order[r.path])

    all_ok = all(r.ok for r in rows)
    if not quiet:
        path_w = max(len("File"), *(len(r.path) for r in rows))
        kind_w = max(len("Kind"), *(len(r.kind) for r in rows))
        found_w = max(len("Version"), *(len(r.found) for r in rows))
        header = f"{'File':<{path_w}}  {'Kind':<{kind_w}}  {'Version':<{found_w}}  Status"
        print(header)
        print("-" * len(header))
        for r in rows:
            status = "OK" if r.ok else f"MISMATCH (expected {canonical})"
            if r.detail:
                status = f"{status} [{r.detail}]"
            print(f"{r.path:<{path_w}}  {r.kind:<{kind_w}}  {r.found:<{found_w}}  {status}")
        print()
        if all_ok:
            print(f"All {len(rows)} managed files are synchronized at {canonical}.")
        else:
            bad = sum(1 for r in rows if not r.ok)
            print(
                f"Version mismatch in {bad} of {len(rows)} managed files (expected {canonical}).",
                file=sys.stderr,
            )

    return 0 if all_ok else 1


def run_set(reader: SourceReader, target_version: str) -> int:
    version = validate_semver(target_version)
    changed: list[str] = []

    updates: list[tuple[str, str]] = []
    updates.append(
        (
            "rust/Cargo.toml",
            update_toml_version(reader.read_text("rust/Cargo.toml"), "workspace.package", "rust/Cargo.toml", version),
        )
    )
    rust_lock_updated, _ = update_cargo_lock(reader.read_text("rust/Cargo.lock"), "rust/Cargo.lock", version)
    updates.append(("rust/Cargo.lock", rust_lock_updated))

    updates.append(
        (
            "src-tauri/Cargo.toml",
            update_toml_version(reader.read_text("src-tauri/Cargo.toml"), "package", "src-tauri/Cargo.toml", version),
        )
    )
    tauri_lock_updated, _ = update_cargo_lock(
        reader.read_text("src-tauri/Cargo.lock"), "src-tauri/Cargo.lock", version
    )
    updates.append(("src-tauri/Cargo.lock", tauri_lock_updated))

    updates.append(
        (
            "src-tauri/tauri.conf.json",
            update_json_paths(
                reader.read_text("src-tauri/tauri.conf.json"),
                (("version",),),
                "src-tauri/tauri.conf.json",
                version,
            ),
        )
    )

    updates.append(
        (
            "src-wasm/Cargo.toml",
            update_toml_version(reader.read_text("src-wasm/Cargo.toml"), "package", "src-wasm/Cargo.toml", version),
        )
    )
    wasm_lock_updated, _ = update_cargo_lock(
        reader.read_text("src-wasm/Cargo.lock"), "src-wasm/Cargo.lock", version
    )
    updates.append(("src-wasm/Cargo.lock", wasm_lock_updated))

    updates.append(
        (
            PLUGINS_TOML,
            update_toml_version(reader.read_text(PLUGINS_TOML), "workspace.package", PLUGINS_TOML, version),
        )
    )
    plugins_members = plugins_member_names(reader)
    plugins_lock_text = reader.read_text(PLUGINS_LOCK)
    missing = plugins_members_missing(plugins_members, plugins_lock_text)
    if missing:
        raise ValueError(
            f"{PLUGINS_LOCK}: no entry for the workspace member(s) {', '.join(missing)}"
            " (update the lockfile first: cargo metadata in plugins/)"
        )
    plugins_lock_updated, _ = update_cargo_lock(
        plugins_lock_text, PLUGINS_LOCK, version, is_tracked=plugins_lock_tracker(plugins_members)
    )
    updates.append((PLUGINS_LOCK, plugins_lock_updated))

    updates.append(
        (
            "web/package.json",
            update_json_paths(
                reader.read_text("web/package.json"),
                (("version",),),
                "web/package.json",
                version,
            ),
        )
    )
    updates.append(
        (
            "web/package-lock.json",
            update_json_paths(
                reader.read_text("web/package-lock.json"),
                (("version",), ("packages", "", "version")),
                "web/package-lock.json",
                version,
            ),
        )
    )

    for rel_path, content in updates:
        if reader.write_text(rel_path, content):
            changed.append(rel_path)

    # Post-write validation ensures every manifest and lockfile matches the requested version.
    check_rc = run_check(reader, expected=version, quiet=True)
    if check_rc != 0:
        raise RuntimeError(f"post-update verification failed for version {version}")

    if changed:
        print(f"Updated {len(changed)} file(s) to {version}:")
        for rel_path in changed:
            print(f"  {rel_path}")
        if PLUGINS_TOML in changed or PLUGINS_LOCK in changed:
            print(
                f"The plugins/ workspace changed: {PLUGINS_SOURCE_MANIFEST} records the SHA-256 of\n"
                f"{PLUGINS_TOML} and {PLUGINS_LOCK}. Run scripts/build-wasm-plugins.sh and commit its\n"
                "output with this change (scripts/release.sh does both for a release)."
            )
    else:
        print(f"All {len(MANAGED_FILES)} managed files are already at {version}.")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Synchronize and validate Brulion's version across all manifests and lockfiles."
    )
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument(
        "--check",
        action="store_true",
        help="Verify all 6 manifests and 5 lockfiles match a single canonical X.Y.Z version.",
    )
    group.add_argument(
        "--set",
        metavar="X.Y.Z",
        help="Set all 6 manifests and 5 lockfiles to canonical SemVer X.Y.Z.",
    )
    group.add_argument(
        "--from-cargo",
        action="store_true",
        help="Read [workspace.package] version from rust/Cargo.toml and apply it to all other manifests and lockfiles.",
    )
    group.add_argument(
        "--list-files",
        action="store_true",
        help=f"Print newline-separated relative paths of all {len(MANAGED_FILES)} managed files.",
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=None,
        help="Repository root directory (default: parent of scripts/).",
    )
    parser.add_argument(
        "--git-ref",
        metavar="REF",
        default=None,
        help="With --check: inspect files from git REF instead of the working tree.",
    )
    parser.add_argument(
        "--expect",
        metavar="X.Y.Z",
        default=None,
        help="With --check: require all files to match X.Y.Z (default: rust/Cargo.toml [workspace.package].version).",
    )
    parser.add_argument(
        "-q",
        "--quiet",
        action="store_true",
        help="With --check: suppress table output and only signal status via exit code.",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    if args.list_files:
        for rel_path in MANAGED_FILES:
            print(rel_path)
        return 0

    if args.git_ref and not args.check:
        parser.error("--git-ref can only be used with --check")
    if args.expect and not args.check:
        parser.error("--expect can only be used with --check")

    root = (
        args.root.resolve()
        if args.root is not None
        else Path(__file__).resolve().parent.parent
    )
    reader = SourceReader(root=root, git_ref=args.git_ref)

    try:
        if args.check:
            return run_check(reader, expected=args.expect, quiet=args.quiet)
        if args.from_cargo:
            cargo_version = read_toml_version(
                reader.read_text("rust/Cargo.toml"), "workspace.package", "rust/Cargo.toml"
            )
            return run_set(reader, cargo_version)
        assert args.set is not None
        return run_set(reader, args.set)
    except (ValueError, FileNotFoundError, RuntimeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
