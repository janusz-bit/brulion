#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Fetch a local, gitignored mirror of obsidianmd/obsidian-help's en/ vault.

LICENSING NOTICE:
  https://github.com/obsidianmd/obsidian-help has no open-source license (all rights reserved),
  whereas Brulion is MIT-licensed. This script writes ONLY inside <root>/.cache/obsidian-help/
  (gitignored via /.cache/ in .gitignore). Never commit upstream prose copied by this script.

Zero external dependencies beyond Python 3 stdlib and `git`.

Examples:
  python3 scripts/fetch-obsidian-help.py
  python3 scripts/fetch-obsidian-help.py --verify
  python3 scripts/fetch-obsidian-help.py --root /tmp/fixture --repo-url /tmp/upstream --commit HEAD
"""
from __future__ import annotations

import argparse
import collections
import json
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

DEFAULT_REPO_URL = "https://github.com/obsidianmd/obsidian-help.git"
PINNED_COMMIT = "470806064063320db1336cf748d74d2479edc650"
CACHE_REL = pathlib.Path(".cache") / "obsidian-help"
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
LICENSE_NOTE = (
    "All rights reserved upstream (no open-source license). "
    "Strictly local gitignored cache under .cache/obsidian-help/; never commit upstream prose."
)


def default_repo_root() -> pathlib.Path:
    return pathlib.Path(__file__).resolve().parents[1]


def safe_mirror_dir(root: pathlib.Path, requested_output: pathlib.Path | None) -> pathlib.Path:
    """Resolve and strictly confine the mirror destination to <root>/.cache/obsidian-help/."""
    resolved_root = root.resolve()
    allowed_dir = (resolved_root / CACHE_REL).resolve()
    if requested_output is None:
        target = allowed_dir
    else:
        raw = requested_output if requested_output.is_absolute() else (resolved_root / requested_output)
        target = raw.resolve()

    # Check both lexical containment and resolved symlink containment.
    if target != allowed_dir and not target.is_relative_to(allowed_dir):
        raise ValueError(
            f"refusing to write outside {CACHE_REL.as_posix()}/: {target} is not inside {allowed_dir}"
        )

    # Reject if any existing path segment between root and target is a symlink escaping root.
    cur = resolved_root
    for part in target.relative_to(resolved_root).parts:
        cur = cur / part
        if cur.is_symlink():
            raise ValueError(f"refusing to traverse symlink inside mirror path: {cur}")

    return target


def ensure_cache_not_tracked(root: pathlib.Path) -> None:
    """Fail if git is tracking any file under .cache/."""
    if not (root / ".git").exists():
        return
    proc = subprocess.run(
        ["git", "-C", str(root), "ls-files", ".cache/"],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode == 0 and proc.stdout.strip():
        raise ValueError(
            "git is tracking files under .cache/; refusing to mirror upstream docs:\n"
            + proc.stdout.strip()
        )


def run_git(args: list[str], cwd: pathlib.Path | None = None) -> str:
    proc = subprocess.run(
        ["git", *args],
        cwd=str(cwd) if cwd else None,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"git {' '.join(args)} failed (exit {proc.returncode}): {proc.stderr.strip() or proc.stdout.strip()}"
        )
    return proc.stdout.strip()


def clone_pinned_en(repo_url: str, commit: str, tmp_dir: pathlib.Path) -> tuple[str, pathlib.Path]:
    """Clone upstream into tmp_dir, checkout the exact commit, and return (sha, en_dir)."""
    checkout = tmp_dir / "upstream"
    if SHA_RE.fullmatch(commit):
        checkout.mkdir(parents=True, exist_ok=True)
        run_git(["init", "-q"], cwd=checkout)
        run_git(["remote", "add", "origin", repo_url], cwd=checkout)
        try:
            run_git(["fetch", "--depth", "1", "origin", commit], cwd=checkout)
        except RuntimeError:
            # Older local servers/fixtures may not serve arbitrary commit fetch directly.
            run_git(["fetch", "origin"], cwd=checkout)
        run_git(["checkout", "--detach", "-q", commit], cwd=checkout)
    else:
        run_git(["clone", "--depth", "1", "-q", repo_url, str(checkout)])
        run_git(["checkout", "--detach", "-q", commit], cwd=checkout)

    resolved_sha = run_git(["rev-parse", "HEAD"], cwd=checkout)
    if not SHA_RE.fullmatch(resolved_sha):
        raise RuntimeError(f"unexpected resolved commit SHA: {resolved_sha!r}")
    if SHA_RE.fullmatch(commit) and resolved_sha != commit:
        raise RuntimeError(f"resolved SHA {resolved_sha} does not match requested {commit}")

    en_dir = checkout / "en"
    if not en_dir.is_dir():
        raise RuntimeError(f"upstream repository does not contain an en/ directory at {resolved_sha}")
    return resolved_sha, en_dir


def collect_en_markdown_files(en_dir: pathlib.Path) -> list[str]:
    """Collect sorted POSIX paths (relative to en/) of all regular *.md files, rejecting symlinks."""
    resolved_en = en_dir.resolve()
    pages: list[str] = []
    for path in sorted(en_dir.rglob("*")):
        rel = path.relative_to(en_dir)
        # Skip hidden entries such as .obsidian/ or .git/
        if any(part.startswith(".") for part in rel.parts):
            continue
        if path.is_symlink():
            raise ValueError(f"refusing to copy symlink from upstream en/: {rel.as_posix()}")
        if not path.is_file():
            continue
        if path.suffix.lower() != ".md":
            continue
        if not path.resolve().is_relative_to(resolved_en):
            raise ValueError(f"upstream path escapes en/: {rel.as_posix()}")
        pages.append(rel.as_posix())
    pages.sort()
    return pages


def folder_counts(pages: list[str]) -> dict[str, int]:
    counts: collections.Counter[str] = collections.Counter()
    for rel in pages:
        if "/" in rel:
            counts[rel.split("/", 1)[0]] += 1
        else:
            counts["(root)"] += 1
    return dict(sorted(counts.items(), key=lambda kv: (kv[0] == "(root)", kv[0].lower())))


def copy_mirror(en_dir: pathlib.Path, mirror_dir: pathlib.Path, pages: list[str], repo_url: str, sha: str) -> dict[str, object]:
    """Replace mirror_dir/en and mirror_dir/MIRROR.json cleanly."""
    mirror_dir.mkdir(parents=True, exist_ok=True)
    dest_en = mirror_dir / "en"
    if dest_en.exists() or dest_en.is_symlink():
        if dest_en.is_symlink() or dest_en.is_file():
            dest_en.unlink()
        else:
            shutil.rmtree(dest_en)
    dest_en.mkdir(parents=True, exist_ok=True)

    for rel in pages:
        src = en_dir / rel
        dst = dest_en / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)

    manifest: dict[str, object] = {
        "schema_version": 1,
        "source": "obsidianmd/obsidian-help",
        "repo_url": repo_url,
        "commit": sha,
        "language": "en",
        "license_note": LICENSE_NOTE,
        "page_count": len(pages),
        "folders": folder_counts(pages),
        "pages": pages,
    }
    manifest_path = mirror_dir / "MIRROR.json"
    manifest_path.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    return manifest


def verify_mirror(mirror_dir: pathlib.Path, expected_commit: str | None) -> list[str]:
    errors: list[str] = []
    manifest_path = mirror_dir / "MIRROR.json"
    dest_en = mirror_dir / "en"
    if not manifest_path.is_file():
        return [f"missing {manifest_path}"]
    if not dest_en.is_dir():
        return [f"missing {dest_en}"]

    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        return [f"invalid JSON in {manifest_path}: {exc}"]

    recorded_commit = manifest.get("commit", "")
    if not isinstance(recorded_commit, str) or not SHA_RE.fullmatch(recorded_commit):
        errors.append(f"invalid commit SHA in MIRROR.json: {recorded_commit!r}")
    elif expected_commit and SHA_RE.fullmatch(expected_commit) and recorded_commit != expected_commit:
        errors.append(f"MIRROR.json commit {recorded_commit} != expected {expected_commit}")

    recorded_pages = manifest.get("pages")
    if not isinstance(recorded_pages, list) or not all(isinstance(p, str) for p in recorded_pages):
        errors.append("MIRROR.json 'pages' must be a list of strings")
        return errors

    if len(recorded_pages) != len(set(recorded_pages)):
        errors.append("MIRROR.json 'pages' contains duplicate entries")
    if manifest.get("page_count") != len(recorded_pages):
        errors.append(
            f"MIRROR.json page_count ({manifest.get('page_count')}) != len(pages) ({len(recorded_pages)})"
        )

    actual_pages = collect_en_markdown_files(dest_en)
    rec_set = set(recorded_pages)
    act_set = set(actual_pages)
    missing = sorted(rec_set - act_set)
    extra = sorted(act_set - rec_set)
    if missing:
        errors.append(f"missing {len(missing)} mirrored file(s), first: {missing[0]}")
    if extra:
        errors.append(f"unexpected {len(extra)} extra file(s), first: {extra[0]}")

    return errors


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Mirror obsidianmd/obsidian-help en/ into .cache/obsidian-help/")
    parser.add_argument("--root", type=pathlib.Path, default=default_repo_root(), help="repository root directory")
    parser.add_argument(
        "--output",
        type=pathlib.Path,
        default=None,
        help="output path (MUST resolve inside <root>/.cache/obsidian-help/)",
    )
    parser.add_argument("--repo-url", default=DEFAULT_REPO_URL, help="upstream git URL or local fixture path")
    parser.add_argument("--commit", default=PINNED_COMMIT, help="pinned upstream commit SHA (default: pinned SHA)")
    parser.add_argument("--verify", action="store_true", help="verify existing local mirror without fetching")
    parser.add_argument("--print-commit", action="store_true", help="print pinned commit SHA and exit")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.print_commit:
        print(PINNED_COMMIT)
        return 0

    try:
        mirror_dir = safe_mirror_dir(args.root, args.output)
        ensure_cache_not_tracked(args.root.resolve())
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2

    if args.verify:
        expected = args.commit if SHA_RE.fullmatch(args.commit) else None
        errors = verify_mirror(mirror_dir, expected)
        if errors:
            for err in errors:
                print(f"FAIL: {err}", file=sys.stderr)
            return 1
        manifest = json.loads((mirror_dir / "MIRROR.json").read_text(encoding="utf-8"))
        print(
            f"OK: {mirror_dir} verified ({manifest['page_count']} pages at {manifest['commit']})"
        )
        return 0

    try:
        with tempfile.TemporaryDirectory(prefix="obsidian-help-fetch-") as td:
            sha, en_dir = clone_pinned_en(args.repo_url, args.commit, pathlib.Path(td))
            pages = collect_en_markdown_files(en_dir)
            if not pages:
                raise RuntimeError(f"no *.md files found under en/ at {sha}")
            manifest = copy_mirror(en_dir, mirror_dir, pages, args.repo_url, sha)
    except Exception as exc:  # noqa: BLE001 - clean CLI error reporting
        print(f"error: {exc}", file=sys.stderr)
        return 1

    print(
        f"Mirrored {manifest['page_count']} en/ Markdown pages from {args.repo_url} @ {manifest['commit']} "
        f"into {mirror_dir}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
