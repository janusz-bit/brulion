#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Verifies Brulion's clean-room Obsidian Help parity checklist and mirror script.

Checks:
  1. scripts/fetch-obsidian-help.py end-to-end against a local fixture git repo:
     - mirrors en/**/*.md into <root>/.cache/obsidian-help/ and writes MIRROR.json
     - --verify passes on a clean mirror and fails on missing/extra files or wrong SHA
     - refuses --output outside <root>/.cache/obsidian-help/
     - refuses symlinks inside upstream en/
     - refuses when git tracks files under .cache/
  2. Self-tests on valid and deliberately broken checklist/index/parity fixtures.
  3. Live repository checks:
     - docs/obsidian-help-index.json matches PINNED_COMMIT from scripts/fetch-obsidian-help.py
     - docs/OBSIDIAN-CHECKLIST.md has 1:1 coverage of every page in docs/obsidian-help-index.json
       with matching valid statuses (implemented | partial | missing | n/a) and non-empty evidence
     - summary/folder counts in docs/obsidian-help-index.json match actual entries
     - if local .cache/obsidian-help/MIRROR.json is present, it matches the index 1:1 (commit + pages)
     - every cited repository path in docs/OBSIDIAN-CHECKLIST.md and docs/OBSIDIAN-PARITY.md exists
       on disk, with zero stale Qt/C++ paths or stale "133 JSON-RPC methods" claims
     - docs/OBSIDIAN-PARITY.md links to OBSIDIAN-CHECKLIST.md
     - git ls-files .cache/ is completely empty

Zero external dependencies (Python 3 stdlib + git).
Usage: python3 tests/scripts/tst_obsidian_checklist.py [repository root]
"""
from __future__ import annotations

import collections
import json
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(
    sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]
).resolve()

VALID_STATUSES = frozenset({"implemented", "partial", "missing", "n/a"})

REPO_PATH_PREFIXES: tuple[str, ...] = (
    "rust/",
    "src-tauri/",
    "src-wasm/",
    "web/",
    "plugins/",
    "clipper/",
    "blood/",
    "mobile/",
    "contracts/",
    "scripts/",
    "tests/",
    "docs/",
    "nix/",
    ".github/",
)

STALE_PATTERNS: tuple[tuple[str, str], ...] = (
    (r"\bsrc/core/", "removed C++ src/core/ path"),
    (r"\bsrc/app/", "removed C++ src/app/ path"),
    (r"\bsrc/platform/", "removed C++ src/platform/ path"),
    (r"\bQSaveFile\b", "removed Qt QSaveFile class"),
    (r"\bCMakeLists\.txt\b", "removed CMakeLists.txt reference"),
    (r"\b133 JSON-RPC methods\b", "stale 133 JSON-RPC methods count"),
)

BACKTICK_RE = re.compile(r"`([^`\n]+)`")
BRACE_EXPANSION_RE = re.compile(r"^(.*)\{([^}]+)\}(.*)$")
TABLE_ROW_RE = re.compile(
    r"^\|\s*`([^`]+\.md)`\s*\|\s*`?([a-z/]+)`?\s*\|\s*(.*?)\s*\|\s*(.*?)\s*\|$"
)


def load_pinned_commit(root: pathlib.Path) -> str:
    script = root / "scripts" / "fetch-obsidian-help.py"
    if not script.is_file():
        raise FileNotFoundError(f"missing {script}")
    proc = subprocess.run(
        [sys.executable, str(script), "--print-commit"],
        capture_output=True,
        text=True,
        check=True,
    )
    sha = proc.stdout.strip()
    if not re.fullmatch(r"[0-9a-f]{40}", sha):
        raise ValueError(f"invalid PINNED_COMMIT from {script}: {sha!r}")
    return sha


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
            if (
                " " in candidate
                or "…" in candidate
                or "*" in candidate
                or "<" in candidate
                or "->" in candidate
            ):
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


def parse_checklist_rows(text: str) -> tuple[list[tuple[int, str, str, str, str]], list[str]]:
    """Return (rows, parse_errors) where each row is (line_no, page_path, status, evidence, notes)."""
    rows: list[tuple[int, str, str, str, str]] = []
    errors: list[str] = []
    for line_no, line in enumerate(text.splitlines(), start=1):
        stripped = line.strip()
        if not stripped.startswith("|"):
            continue
        m = TABLE_ROW_RE.match(stripped)
        if m:
            page_path, status, evidence, notes = m.groups()
            rows.append((line_no, page_path.strip(), status.strip(), evidence.strip(), notes.strip()))
    return rows, errors


def check_repo(root: pathlib.Path, pinned_commit: str | None = None) -> list[str]:
    errors: list[str] = []
    index_path = root / "docs" / "obsidian-help-index.json"
    checklist_path = root / "docs" / "OBSIDIAN-CHECKLIST.md"
    parity_path = root / "docs" / "OBSIDIAN-PARITY.md"

    if not index_path.is_file():
        return [f"missing {index_path.relative_to(root)}"]
    if not checklist_path.is_file():
        return [f"missing {checklist_path.relative_to(root)}"]
    if not parity_path.is_file():
        return [f"missing {parity_path.relative_to(root)}"]

    try:
        index_data = json.loads(index_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        return [f"docs/obsidian-help-index.json: invalid JSON: {exc}"]

    if pinned_commit is None:
        try:
            pinned_commit = load_pinned_commit(root)
        except Exception as exc:  # noqa: BLE001
            errors.append(str(exc))
            pinned_commit = ""

    idx_commit = index_data.get("commit", "")
    if not isinstance(idx_commit, str) or not re.fullmatch(r"[0-9a-f]{40}", idx_commit):
        errors.append(f"docs/obsidian-help-index.json: invalid commit SHA: {idx_commit!r}")
    elif pinned_commit and idx_commit != pinned_commit:
        errors.append(
            f"docs/obsidian-help-index.json: commit {idx_commit} != script PINNED_COMMIT {pinned_commit}"
        )

    pages = index_data.get("pages")
    if not isinstance(pages, list) or not pages:
        return errors + ["docs/obsidian-help-index.json: 'pages' must be a non-empty list"]

    idx_map: dict[str, dict[str, object]] = {}
    status_counter: collections.Counter[str] = collections.Counter()
    folder_counter: collections.Counter[str] = collections.Counter()

    for i, entry in enumerate(pages):
        if not isinstance(entry, dict):
            errors.append(f"docs/obsidian-help-index.json: pages[{i}] must be an object")
            continue
        path = entry.get("path")
        folder = entry.get("folder")
        status = entry.get("status")
        evidence = entry.get("evidence")
        notes = entry.get("notes")
        if not isinstance(path, str) or not path.endswith(".md"):
            errors.append(f"docs/obsidian-help-index.json: pages[{i}] invalid path: {path!r}")
            continue
        if path in idx_map:
            errors.append(f"docs/obsidian-help-index.json: duplicate page path: {path}")
            continue
        expected_folder = path.split("/", 1)[0] if "/" in path else "(root)"
        if folder != expected_folder:
            errors.append(
                f"docs/obsidian-help-index.json: {path} has folder {folder!r}, expected {expected_folder!r}"
            )
        if status not in VALID_STATUSES:
            errors.append(f"docs/obsidian-help-index.json: {path} invalid status {status!r}")
        if not isinstance(evidence, str) or not evidence.strip():
            errors.append(f"docs/obsidian-help-index.json: {path} missing evidence")
        if not isinstance(notes, str) or not notes.strip():
            errors.append(f"docs/obsidian-help-index.json: {path} missing notes/rationale")
        idx_map[path] = entry
        if isinstance(status, str):
            status_counter[status] += 1
        folder_counter[expected_folder] += 1

    if index_data.get("page_count") != len(pages):
        errors.append(
            f"docs/obsidian-help-index.json: page_count ({index_data.get('page_count')}) != len(pages) ({len(pages)})"
        )

    idx_paths_sorted = sorted(idx_map.keys())
    raw_paths = [p.get("path") for p in pages if isinstance(p, dict)]
    if raw_paths != idx_paths_sorted:
        errors.append("docs/obsidian-help-index.json: 'pages' must be sorted by path")

    recorded_status_counts = index_data.get("status_counts")
    expected_status_counts = {s: status_counter.get(s, 0) for s in sorted(VALID_STATUSES)}
    if recorded_status_counts != expected_status_counts:
        errors.append(
            f"docs/obsidian-help-index.json: status_counts {recorded_status_counts} != actual {expected_status_counts}"
        )

    recorded_folder_counts = index_data.get("folder_counts")
    expected_folder_counts = dict(sorted(folder_counter.items(), key=lambda kv: (kv[0] == "(root)", kv[0].lower())))
    if recorded_folder_counts != expected_folder_counts:
        errors.append(
            f"docs/obsidian-help-index.json: folder_counts mismatch (expected {expected_folder_counts})"
        )

    # Check OBSIDIAN-CHECKLIST.md 1:1 parity with index.
    checklist_text = checklist_path.read_text(encoding="utf-8")
    rows, row_errors = parse_checklist_rows(checklist_text)
    errors.extend(row_errors)

    seen_md: dict[str, tuple[int, str]] = {}
    for line_no, page_path, status, evidence, notes in rows:
        if page_path in seen_md:
            errors.append(
                f"docs/OBSIDIAN-CHECKLIST.md:{line_no}: duplicate page '{page_path}' (first at line {seen_md[page_path][0]})"
            )
            continue
        seen_md[page_path] = (line_no, status)
        if status not in VALID_STATUSES:
            errors.append(
                f"docs/OBSIDIAN-CHECKLIST.md:{line_no}: invalid status '{status}' for '{page_path}'"
            )
        if not evidence or evidence in ("-", "—", "TBD"):
            errors.append(
                f"docs/OBSIDIAN-CHECKLIST.md:{line_no}: missing evidence for '{page_path}'"
            )
        if not notes or notes in ("-", "—", "TBD"):
            errors.append(
                f"docs/OBSIDIAN-CHECKLIST.md:{line_no}: missing notes/rationale for '{page_path}'"
            )
        if page_path in idx_map and idx_map[page_path].get("status") != status:
            errors.append(
                f"docs/OBSIDIAN-CHECKLIST.md:{line_no}: status mismatch for '{page_path}': "
                f"md={status!r} vs index={idx_map[page_path].get('status')!r}"
            )

    missing_in_md = sorted(set(idx_map.keys()) - set(seen_md.keys()))
    extra_in_md = sorted(set(seen_md.keys()) - set(idx_map.keys()))
    if missing_in_md:
        errors.append(
            f"docs/OBSIDIAN-CHECKLIST.md: missing {len(missing_in_md)} page(s), first: {missing_in_md[0]}"
        )
    if extra_in_md:
        errors.append(
            f"docs/OBSIDIAN-CHECKLIST.md: extra {len(extra_in_md)} page(s) not in index, first: {extra_in_md[0]}"
        )

    # If local mirror exists, assert exact 1:1 match with index.
    mirror_manifest = root / ".cache" / "obsidian-help" / "MIRROR.json"
    if mirror_manifest.is_file():
        mirror = json.loads(mirror_manifest.read_text(encoding="utf-8"))
        mirror_pages = set(mirror.get("pages", []))
        idx_pages = set(idx_map.keys())
        if mirror.get("commit") != idx_commit:
            errors.append(
                f".cache/obsidian-help/MIRROR.json commit {mirror.get('commit')} != index {idx_commit}"
            )
        if mirror_pages != idx_pages:
            diff_m = sorted(mirror_pages - idx_pages)
            diff_i = sorted(idx_pages - mirror_pages)
            errors.append(
                f"index vs MIRROR.json page mismatch: missing_in_index={diff_m[:3]}, extra_in_index={diff_i[:3]}"
            )

    # Verify cited paths and absence of stale references in both Markdown docs.
    parity_text = parity_path.read_text(encoding="utf-8")
    for rel_name, doc_text in (
        ("docs/OBSIDIAN-CHECKLIST.md", checklist_text),
        ("docs/OBSIDIAN-PARITY.md", parity_text),
    ):
        for line_no, cited in extract_repo_paths(doc_text):
            if not (root / cited).exists():
                errors.append(f"{rel_name}:{line_no}: cited repository path does not exist: {cited}")
        for pat, label in STALE_PATTERNS:
            m = re.search(pat, doc_text)
            if m:
                line_no = doc_text.count("\n", 0, m.start()) + 1
                errors.append(f"{rel_name}:{line_no}: {label} ({m.group(0)!r})")

    if "OBSIDIAN-CHECKLIST.md" not in parity_text:
        errors.append("docs/OBSIDIAN-PARITY.md: must link to docs/OBSIDIAN-CHECKLIST.md")

    # Verify folder-level summary rows in docs/OBSIDIAN-PARITY.md (when present) match the index.
    if "## 1. Parity Summary" in parity_text:
        by_folder_status: dict[str, collections.Counter[str]] = collections.defaultdict(collections.Counter)
        for entry in idx_map.values():
            by_folder_status[str(entry["folder"])][str(entry["status"])] += 1
        for folder, counts in sorted(by_folder_status.items(), key=lambda kv: (kv[0] == "(root)", kv[0].lower())):
            total = sum(counts.values())
            expected_row = (
                f"| {folder} | {total} | {counts['implemented']} | {counts['partial']} | "
                f"{counts['missing']} | {counts['n/a']} |"
            )
            if expected_row not in parity_text:
                errors.append(f"docs/OBSIDIAN-PARITY.md: missing or mismatched folder row: {expected_row}")

    # Verify .cache/ is never tracked in git.
    if (root / ".git").exists():
        proc = subprocess.run(
            ["git", "-C", str(root), "ls-files", ".cache/"],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode == 0 and proc.stdout.strip():
            errors.append(f".cache/ must not be tracked by git: {proc.stdout.strip()}")

    return errors


def run_fetch_script_tests(script: pathlib.Path) -> None:
    with tempfile.TemporaryDirectory(prefix="obsidian-fetch-test-") as td:
        tmp = pathlib.Path(td)
        upstream = tmp / "upstream"
        (upstream / "en" / "Bases").mkdir(parents=True)
        (upstream / "en" / "Editing and formatting").mkdir(parents=True)
        (upstream / "pl").mkdir(parents=True)
        (upstream / "en" / "Home.md").write_text("# Home\nFixture.\n", encoding="utf-8")
        (upstream / "en" / "Bases" / "Introduction.md").write_text("# Bases\n", encoding="utf-8")
        (upstream / "en" / "Editing and formatting" / "Callouts.md").write_text("# Callouts\n", encoding="utf-8")
        (upstream / "en" / "ignore.txt").write_text("not markdown\n", encoding="utf-8")
        (upstream / "pl" / "Dom.md").write_text("# Dom\n", encoding="utf-8")

        subprocess.run(["git", "-C", str(upstream), "init", "-q"], check=True)
        subprocess.run(["git", "-C", str(upstream), "config", "user.email", "test@example.invalid"], check=True)
        subprocess.run(["git", "-C", str(upstream), "config", "user.name", "Test"], check=True)
        subprocess.run(["git", "-C", str(upstream), "add", "."], check=True)
        subprocess.run(["git", "-C", str(upstream), "commit", "-q", "-m", "init"], check=True)
        sha = subprocess.check_output(
            ["git", "-C", str(upstream), "rev-parse", "HEAD"], text=True
        ).strip()

        target_root = tmp / "repo"
        target_root.mkdir()
        (target_root / ".gitignore").write_text("/.cache/\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(target_root), "init", "-q"], check=True)
        subprocess.run(["git", "-C", str(target_root), "config", "user.email", "test@example.invalid"], check=True)
        subprocess.run(["git", "-C", str(target_root), "config", "user.name", "Test"], check=True)

        # 1. Refuse --output outside <root>/.cache/obsidian-help/
        outside = tmp / "escape"
        proc = subprocess.run(
            [
                sys.executable,
                str(script),
                "--root",
                str(target_root),
                "--output",
                str(outside),
                "--repo-url",
                str(upstream),
                "--commit",
                sha,
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc.returncode != 0 and "refusing to write outside" in proc.stderr, proc.stderr
        assert not outside.exists()
        print("PASS   : fetch self-test: refuses --output outside .cache/obsidian-help/")

        # 2. Successful fetch against local fixture repo pinned by SHA
        proc = subprocess.run(
            [
                sys.executable,
                str(script),
                "--root",
                str(target_root),
                "--repo-url",
                str(upstream),
                "--commit",
                sha,
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc.returncode == 0, f"fetch failed: {proc.stderr}"
        mirror_dir = target_root / ".cache" / "obsidian-help"
        manifest = json.loads((mirror_dir / "MIRROR.json").read_text(encoding="utf-8"))
        assert manifest["commit"] == sha
        assert manifest["page_count"] == 3
        assert manifest["pages"] == [
            "Bases/Introduction.md",
            "Editing and formatting/Callouts.md",
            "Home.md",
        ]
        assert not (mirror_dir / "en" / "ignore.txt").exists()
        assert not (mirror_dir / "en" / "pl").exists()
        print("PASS   : fetch self-test: mirrors en/**/*.md cleanly with pinned SHA & MIRROR.json")

        # 3. --verify passes on clean mirror
        proc = subprocess.run(
            [
                sys.executable,
                str(script),
                "--root",
                str(target_root),
                "--commit",
                sha,
                "--verify",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc.returncode == 0, proc.stderr
        print("PASS   : fetch self-test: --verify passes on clean mirror")

        # 4. --verify fails when a mirrored page is removed
        (mirror_dir / "en" / "Home.md").unlink()
        proc = subprocess.run(
            [
                sys.executable,
                str(script),
                "--root",
                str(target_root),
                "--commit",
                sha,
                "--verify",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc.returncode != 0 and "missing" in proc.stderr, proc.stderr
        print("PASS   : fetch self-test: --verify fails when a mirrored file is missing")

        # 5. Refuse symlinks in upstream en/
        (upstream / "en" / "evil.md").symlink_to("/etc/hostname")
        subprocess.run(["git", "-C", str(upstream), "add", "."], check=True)
        subprocess.run(["git", "-C", str(upstream), "commit", "-q", "-m", "symlink"], check=True)
        bad_sha = subprocess.check_output(
            ["git", "-C", str(upstream), "rev-parse", "HEAD"], text=True
        ).strip()
        proc = subprocess.run(
            [
                sys.executable,
                str(script),
                "--root",
                str(target_root),
                "--repo-url",
                str(upstream),
                "--commit",
                bad_sha,
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc.returncode != 0 and "symlink" in proc.stderr, proc.stderr
        print("PASS   : fetch self-test: refuses symlinks inside upstream en/")

        # 6. Refuse when git tracks a file under .cache/
        tracked = target_root / ".cache" / "leak.md"
        tracked.parent.mkdir(parents=True, exist_ok=True)
        tracked.write_text("leaked\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(target_root), "add", "-f", ".cache/leak.md"], check=True)
        proc = subprocess.run(
            [
                sys.executable,
                str(script),
                "--root",
                str(target_root),
                "--repo-url",
                str(upstream),
                "--commit",
                sha,
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        assert proc.returncode != 0 and "tracking files under .cache/" in proc.stderr, proc.stderr
        print("PASS   : fetch self-test: refuses when git tracks files under .cache/")


def run_checklist_self_tests() -> None:
    sha = "a" * 40

    def make_valid_fixture(tmp: pathlib.Path) -> None:
        (tmp / "docs").mkdir(parents=True, exist_ok=True)
        (tmp / "rust/crates/demo/src").mkdir(parents=True, exist_ok=True)
        (tmp / "rust/crates/demo/src/lib.rs").write_text("", encoding="utf-8")
        idx = {
            "schema_version": 1,
            "source": "obsidianmd/obsidian-help",
            "commit": sha,
            "page_count": 2,
            "status_counts": {"implemented": 1, "missing": 0, "n/a": 1, "partial": 0},
            "folder_counts": {"Bases": 1, "(root)": 1},
            "pages": [
                {
                    "path": "Bases/Intro.md",
                    "folder": "Bases",
                    "status": "implemented",
                    "evidence": "`rust/crates/demo/src/lib.rs`",
                    "notes": "Implemented in demo crate.",
                },
                {
                    "path": "Home.md",
                    "folder": "(root)",
                    "status": "n/a",
                    "evidence": "Obsidian portal home page.",
                    "notes": "Brulion uses `docs/guide/en/`.",
                },
            ],
        }
        (tmp / "docs/obsidian-help-index.json").write_text(
            json.dumps(idx, indent=2) + "\n", encoding="utf-8"
        )
        (tmp / "docs/OBSIDIAN-CHECKLIST.md").write_text(
            "# Checklist\n\n"
            "| Page | Status | Evidence | Notes |\n"
            "| --- | --- | --- | --- |\n"
            "| `Bases/Intro.md` | `implemented` | `rust/crates/demo/src/lib.rs` | Implemented in demo crate. |\n"
            "| `Home.md` | `n/a` | Obsidian portal home page. | Brulion uses its own guide. |\n",
            encoding="utf-8",
        )
        (tmp / "docs/OBSIDIAN-PARITY.md").write_text(
            "# Parity\n\nSee [OBSIDIAN-CHECKLIST.md](OBSIDIAN-CHECKLIST.md).\n\n"
            "Uses `rust/crates/demo/src/lib.rs`.\n",
            encoding="utf-8",
        )

    with tempfile.TemporaryDirectory(prefix="obsidian-check-test-") as td:
        tmp = pathlib.Path(td)
        make_valid_fixture(tmp)
        assert check_repo(tmp, pinned_commit=sha) == [], check_repo(tmp, pinned_commit=sha)
        print("PASS   : self-test: valid checklist fixture passes")

        # Missing page in markdown
        (tmp / "docs/OBSIDIAN-CHECKLIST.md").write_text(
            "| `Bases/Intro.md` | `implemented` | `rust/crates/demo/src/lib.rs` | Ok. |\n",
            encoding="utf-8",
        )
        errs = check_repo(tmp, pinned_commit=sha)
        assert any("missing 1 page" in e for e in errs), errs
        print("PASS   : self-test: missing page in checklist fails")

        # Duplicate page
        make_valid_fixture(tmp)
        with (tmp / "docs/OBSIDIAN-CHECKLIST.md").open("a", encoding="utf-8") as fh:
            fh.write("| `Home.md` | `n/a` | Dup. | Dup. |\n")
        errs = check_repo(tmp, pinned_commit=sha)
        assert any("duplicate page" in e for e in errs), errs
        print("PASS   : self-test: duplicate page fails")

        # Invalid status
        make_valid_fixture(tmp)
        (tmp / "docs/OBSIDIAN-CHECKLIST.md").write_text(
            "| `Bases/Intro.md` | `todo` | `rust/crates/demo/src/lib.rs` | Bad status. |\n"
            "| `Home.md` | `n/a` | Portal. | N/A. |\n",
            encoding="utf-8",
        )
        errs = check_repo(tmp, pinned_commit=sha)
        assert any("invalid status" in e for e in errs), errs
        print("PASS   : self-test: invalid status fails")

        # Empty evidence
        make_valid_fixture(tmp)
        (tmp / "docs/OBSIDIAN-CHECKLIST.md").write_text(
            "| `Bases/Intro.md` | `implemented` | - | Missing proof. |\n"
            "| `Home.md` | `n/a` | Portal. | N/A. |\n",
            encoding="utf-8",
        )
        errs = check_repo(tmp, pinned_commit=sha)
        assert any("missing evidence" in e for e in errs), errs
        print("PASS   : self-test: missing evidence fails")

        # Broken cited path
        make_valid_fixture(tmp)
        with (tmp / "docs/OBSIDIAN-PARITY.md").open("a", encoding="utf-8") as fh:
            fh.write("See `rust/crates/ghost/src/lib.rs`.\n")
        errs = check_repo(tmp, pinned_commit=sha)
        assert any("does not exist" in e and "ghost" in e for e in errs), errs
        print("PASS   : self-test: non-existent cited repo path fails")

        # Stale 133 JSON-RPC count
        make_valid_fixture(tmp)
        with (tmp / "docs/OBSIDIAN-PARITY.md").open("a", encoding="utf-8") as fh:
            fh.write("133 JSON-RPC methods.\n")
        errs = check_repo(tmp, pinned_commit=sha)
        assert any("133 JSON-RPC methods" in e for e in errs), errs
        print("PASS   : self-test: stale 133 JSON-RPC methods claim fails")


def main() -> int:
    run_fetch_script_tests(ROOT / "scripts" / "fetch-obsidian-help.py")
    run_checklist_self_tests()

    errors = check_repo(ROOT)
    if errors:
        for err in errors:
            print(f"FAIL   : {err}", file=sys.stderr)
        print(f"\ntst_obsidian_checklist: {len(errors)} failure(s)", file=sys.stderr)
        return 1

    index_data = json.loads((ROOT / "docs" / "obsidian-help-index.json").read_text(encoding="utf-8"))
    print(
        f"PASS   : docs/obsidian-help-index.json & docs/OBSIDIAN-CHECKLIST.md "
        f"({index_data['page_count']} pages @ {index_data['commit'][:12]})"
    )
    print(f"PASS   : status counts = {index_data['status_counts']}")
    print("PASS   : all cited repository paths exist and zero stale Qt/133-RPC claims")
    print("PASS   : .cache/ is untracked in git")
    print("\ntst_obsidian_checklist: all passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
