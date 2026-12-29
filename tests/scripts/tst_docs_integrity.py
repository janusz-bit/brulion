#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Verifies core documentation integrity against the live repository:

  * docs/ARCHITECTURE.md contains every section heading cited across docs/, rust/, and src-tauri/,
    and contains no stale C++/Qt/CMake paths or classes removed in Phase 10 (#167).
  * docs/THREAT_MODEL.md references only existing repository paths in backticks, and Section 4
    ("Known Open Security & Hardening Items") does not list the four already-implemented items.
  * docs/CODE.md contains no references to removed crates (brulion-app-projects, brulion-app-chats,
    brulion-app-ai-devices, brulion-app-navigation).
  * docs/guide/{en,pl,de}/{Drawings,Rysunki,Zeichnungen}.md contain no stale Qt browser claims.

Also runs self-tests on broken and valid temporary fixture trees to prove each check fails when
documentation drifts.

Zero external dependencies (Python 3 stdlib only).
Usage: python3 tests/scripts/tst_docs_integrity.py [repository root]
"""
from __future__ import annotations

import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(
    sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]
).resolve()

REQUIRED_ARCHITECTURE_HEADINGS: tuple[str, ...] = (
    "Layers",
    "Principles",
    "Logging",
    "Vault threading",
    "Data safety",
    "Sync guards",
    "Security",
    "Process memory",
    "The model on the device",
    "Build, test, packaging",
)

STALE_ARCHITECTURE_PATTERNS: tuple[tuple[str, str], ...] = (
    (r"\bsrc/core/", "removed C++ src/core/ path"),
    (r"\bsrc/app/", "removed C++ src/app/ path"),
    (r"\bsrc/platform/", "removed C++ src/platform/ path"),
    (r"\bQSaveFile\b", "removed Qt QSaveFile class"),
    (r"\bQFileSystemWatcher\b", "removed Qt QFileSystemWatcher class"),
    (r"\bCMakeLists\.txt\b", "removed CMakeLists.txt reference"),
    (r"\bbrulion_add_core_module\b", "removed CMake macro"),
    (r"\btst_[a-z0-9_]+\.cpp\b", "removed QtTest .cpp file"),
    (r"\bQt 6\.12\b", "removed Qt 6.12 build reference"),
)

REMOVED_CODE_CRATES: tuple[str, ...] = (
    "brulion-app-projects",
    "brulion-app-chats",
    "brulion-app-ai-devices",
    "brulion-app-navigation",
)

RESOLVED_THREAT_MODEL_SECTION4_MARKERS: tuple[tuple[str, str], ...] = (
    (r"allow-copy-image-clipboard", "resolved Android vault-jail item still listed as open"),
    (r"Broken TLS in `brulion-cli mcp serve`", "resolved rustls TLS item still listed as open"),
    (r"3-tool legacy listener", "resolved MCP supervisor item still listed as open"),
    (r"Static recursion audit, parser limit-ladder", "resolved recursion/BiDi item still listed as open"),
)

STALE_DRAWINGS_GUIDE_PATTERNS: tuple[tuple[str, str], ...] = (
    (r"browser build of Qt", "stale Qt reference in English Drawings guide"),
    (r"przeglądarkowa wersja Qt", "stale Qt reference in Polish Drawings guide"),
    (r"Browser-Variante von Qt", "stale Qt reference in German Drawings guide"),
)

REPO_PATH_PREFIXES: tuple[str, ...] = (
    "rust/",
    "src-tauri/",
    "src-wasm/",
    "web/",
    "plugins/",
    "blood/",
    "mobile/",
    "contracts/",
    "scripts/",
    "tests/",
    "docs/",
    "nix/",
    ".github/",
)

BACKTICK_RE = re.compile(r"`([^`\n]+)`")
BRACE_EXPANSION_RE = re.compile(r"^(.*)\{([^}]+)\}(.*)$")


def extract_headings(text: str) -> list[str]:
    headings: list[str] = []
    in_fence = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("```") or stripped.startswith("````"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        m = re.match(r"^#{1,6}\s+(.+?)\s*$", line)
        if m:
            headings.append(m.group(1))
    return headings


def check_architecture(root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    arch_path = root / "docs/ARCHITECTURE.md"
    if not arch_path.is_file():
        return ["missing docs/ARCHITECTURE.md"]
    text = arch_path.read_text(encoding="utf-8")
    headings = extract_headings(text)
    lower_headings = [h.lower() for h in headings]

    for required in REQUIRED_ARCHITECTURE_HEADINGS:
        req_l = required.lower()
        if not any(h == req_l or h.startswith(req_l + " ") or h.startswith(req_l + " (") for h in lower_headings):
            errors.append(f"docs/ARCHITECTURE.md: missing required cited heading '{required}'")

    for pat, label in STALE_ARCHITECTURE_PATTERNS:
        m = re.search(pat, text)
        if m:
            line_no = text.count("\n", 0, m.start()) + 1
            errors.append(f"docs/ARCHITECTURE.md:{line_no}: {label} ({m.group(0)!r})")

    return errors


def expand_braces(path_str: str) -> list[str]:
    m = BRACE_EXPANSION_RE.match(path_str)
    if not m:
        return [path_str]
    prefix, body, suffix = m.groups()
    out: list[str] = []
    for part in body.split(","):
        out.extend(expand_braces(prefix + part.strip() + suffix))
    return out


def extract_repo_paths(text: str) -> list[tuple[int, str]]:
    found: list[tuple[int, str]] = []
    for line_no, line in enumerate(text.splitlines(), start=1):
        for token in BACKTICK_RE.findall(line):
            candidate = token.strip()
            if " " in candidate or "…" in candidate or "*" in candidate or "<" in candidate:
                continue
            if not candidate.startswith(REPO_PATH_PREFIXES):
                continue
            candidate = candidate.split(":", 1)[0].split("#", 1)[0]
            if candidate.endswith("/"):
                candidate = candidate.rstrip("/")
            if not candidate:
                continue
            for expanded in expand_braces(candidate):
                found.append((line_no, expanded))
    return found


def check_threat_model(root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    tm_path = root / "docs/THREAT_MODEL.md"
    if not tm_path.is_file():
        return ["missing docs/THREAT_MODEL.md"]
    text = tm_path.read_text(encoding="utf-8")

    for line_no, rel in extract_repo_paths(text):
        if not (root / rel).exists():
            errors.append(f"docs/THREAT_MODEL.md:{line_no}: referenced path does not exist: {rel}")

    sec4_idx = text.find("## 4. Known Open Security")
    if sec4_idx == -1:
        errors.append("docs/THREAT_MODEL.md: missing '## 4. Known Open Security' section")
    else:
        sec4 = text[sec4_idx:]
        for pat, msg in RESOLVED_THREAT_MODEL_SECTION4_MARKERS:
            if re.search(pat, sec4):
                errors.append(f"docs/THREAT_MODEL.md Section 4: {msg}")

    return errors


def check_code_doc(root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    code_path = root / "docs/CODE.md"
    if not code_path.is_file():
        return ["missing docs/CODE.md"]
    text = code_path.read_text(encoding="utf-8")
    for crate in REMOVED_CODE_CRATES:
        m = re.search(rf"\b{re.escape(crate)}\b", text)
        if m:
            line_no = text.count("\n", 0, m.start()) + 1
            errors.append(f"docs/CODE.md:{line_no}: references removed crate '{crate}'")
    return errors


def check_drawings_guides(root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    guides = (
        "docs/guide/en/Drawings.md",
        "docs/guide/pl/Rysunki.md",
        "docs/guide/de/Zeichnungen.md",
    )
    for rel in guides:
        p = root / rel
        if not p.is_file():
            errors.append(f"missing {rel}")
            continue
        text = p.read_text(encoding="utf-8")
        for pat, msg in STALE_DRAWINGS_GUIDE_PATTERNS:
            m = re.search(pat, text)
            if m:
                line_no = text.count("\n", 0, m.start()) + 1
                errors.append(f"{rel}:{line_no}: {msg}")
    return errors


def run_all(root: pathlib.Path) -> list[str]:
    return (
        check_architecture(root)
        + check_threat_model(root)
        + check_code_doc(root)
        + check_drawings_guides(root)
    )


def run_self_tests() -> None:
    def make_valid_tree(tmp: pathlib.Path) -> None:
        (tmp / "docs/guide/en").mkdir(parents=True, exist_ok=True)
        (tmp / "docs/guide/pl").mkdir(parents=True, exist_ok=True)
        (tmp / "docs/guide/de").mkdir(parents=True, exist_ok=True)
        (tmp / "rust/crates/brulion-crypto/src").mkdir(parents=True, exist_ok=True)
        (tmp / "rust/crates/brulion-crypto/src/lib.rs").write_text("", encoding="utf-8")

        (tmp / "docs/ARCHITECTURE.md").write_text(
            "\n".join(
                [
                    "# Brulion — architecture",
                    "## Layers",
                    "### Principles",
                    "### Process memory",
                    "### The model on the device",
                    "## Logging (the event log)",
                    "## Vault threading",
                    "## Data safety",
                    "### Sync guards",
                    "## Security (encrypted notes and the app lock)",
                    "## Build, test, packaging",
                ]
            )
            + "\n",
            encoding="utf-8",
        )
        (tmp / "docs/THREAT_MODEL.md").write_text(
            "# Threat Model\n\nUses `rust/crates/brulion-crypto/src/lib.rs`.\n\n"
            "## 4. Known Open Security & Hardening Items\n\n* Windows named-pipe DACL.\n",
            encoding="utf-8",
        )
        (tmp / "docs/CODE.md").write_text(
            "# Code mode\n\nLives in `src-tauri/src/code_mode.rs`.\n",
            encoding="utf-8",
        )
        for rel in (
            "docs/guide/en/Drawings.md",
            "docs/guide/pl/Rysunki.md",
            "docs/guide/de/Zeichnungen.md",
        ):
            (tmp / rel).write_text("# Drawings\n\nClean guide.\n", encoding="utf-8")

    with tempfile.TemporaryDirectory() as td:
        tmp = pathlib.Path(td)
        make_valid_tree(tmp)
        assert run_all(tmp) == [], f"expected valid fixture to pass, got {run_all(tmp)}"
        print("PASS   : self-test: valid fixture passes all doc integrity checks")

        # 1. Missing required ARCHITECTURE heading fails
        (tmp / "docs/ARCHITECTURE.md").write_text("# Arch\n## Layers\n", encoding="utf-8")
        errs = check_architecture(tmp)
        assert any("Vault threading" in e for e in errs), errs
        print("PASS   : self-test: missing cited ARCHITECTURE heading fails")

        # 2. Stale Qt/C++ path in ARCHITECTURE fails
        make_valid_tree(tmp)
        with (tmp / "docs/ARCHITECTURE.md").open("a", encoding="utf-8") as fh:
            fh.write("\nUses `QSaveFile` in `src/core/vault/vault.cpp`.\n")
        errs = check_architecture(tmp)
        assert any("QSaveFile" in e for e in errs) and any("src/core/" in e for e in errs), errs
        print("PASS   : self-test: stale Qt/C++ references in ARCHITECTURE fail")

        # 3. Missing path in THREAT_MODEL fails
        make_valid_tree(tmp)
        with (tmp / "docs/THREAT_MODEL.md").open("a", encoding="utf-8") as fh:
            fh.write("\nSee `rust/crates/does-not-exist/src/lib.rs`.\n")
        errs = check_threat_model(tmp)
        assert any("does-not-exist" in e for e in errs), errs
        print("PASS   : self-test: broken path in THREAT_MODEL fails")

        # 4. Resolved item in THREAT_MODEL Section 4 fails
        make_valid_tree(tmp)
        with (tmp / "docs/THREAT_MODEL.md").open("a", encoding="utf-8") as fh:
            fh.write("\n* Remove `allow-copy-image-clipboard`.\n")
        errs = check_threat_model(tmp)
        assert any("allow-copy-image-clipboard" in e or "Android vault-jail" in e for e in errs), errs
        print("PASS   : self-test: resolved item in THREAT_MODEL Section 4 fails")

        # 5. Removed crate in CODE.md fails
        make_valid_tree(tmp)
        (tmp / "docs/CODE.md").write_text("Lives in `brulion-app-projects`.\n", encoding="utf-8")
        errs = check_code_doc(tmp)
        assert any("brulion-app-projects" in e for e in errs), errs
        print("PASS   : self-test: removed crate reference in CODE.md fails")

        # 6. Stale Qt claim in Drawings guide fails
        make_valid_tree(tmp)
        (tmp / "docs/guide/en/Drawings.md").write_text(
            "The browser build of Qt cannot render PDFs.\n", encoding="utf-8"
        )
        errs = check_drawings_guides(tmp)
        assert any("stale Qt" in e for e in errs), errs
        print("PASS   : self-test: stale Qt claim in Drawings guide fails")


def main() -> int:
    run_self_tests()
    errors = run_all(ROOT)
    if errors:
        for err in errors:
            print(f"FAIL   : {err}", file=sys.stderr)
        print(f"\ntst_docs_integrity: {len(errors)} failure(s)", file=sys.stderr)
        return 1
    print("PASS   : docs/ARCHITECTURE.md headings and zero stale C++/Qt references")
    print("PASS   : docs/THREAT_MODEL.md paths and Section 4 reconciled")
    print("PASS   : docs/CODE.md zero removed-crate references")
    print("PASS   : docs/guide/{en,pl,de} Drawings guides zero stale Qt claims")
    print("\ntst_docs_integrity: all passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
