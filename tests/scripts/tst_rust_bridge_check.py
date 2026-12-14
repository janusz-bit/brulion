#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Tests scripts/rust-bridge-check.py on synthetic repositories and the real repository.

Verifies R11 (core crate `#![forbid(unsafe_code)]` and workspace lints) and R13 (`cargo-deny`
coverage including `advisories`, `licenses`, `bans`, `sources` across all four Cargo workspaces
`rust/`, `src-tauri/`, `src-wasm/`, `plugins/` and their CI workflows).

Usage: tests/scripts/tst_rust_bridge_check.py [repository root]
"""
from __future__ import annotations

import importlib.util
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2])
SCRIPT = ROOT / "scripts" / "rust-bridge-check.py"

spec = importlib.util.spec_from_file_location("rust_bridge_check", SCRIPT)
assert spec is not None and spec.loader is not None
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)

failed = 0


def expect(what: str, ok: object, detail: str = "") -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        suffix = f" ({detail})" if detail else ""
        print(f"FAIL!  : {what}{suffix}")
        failed += 1


VALID_DENY_TOML = """\
[licenses]
allow = ["AGPL-3.0-or-later", "MIT"]

[bans]
wildcards = "deny"

[sources]
unknown-registry = "deny"
unknown-git = "deny"

[advisories]
yanked = "deny"
"""


def write_file(path: pathlib.Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")


def make_workflow(
    ws: str,
    *,
    deny_cmd: str | None = None,
    include_install: bool = True,
    include_deny_path: bool = True,
    include_pr: bool = True,
) -> str:
    if deny_cmd is None:
        cfg = "deny.toml" if ws == "rust" else "../rust/deny.toml"
        deny_cmd = f"cargo deny --config {cfg} --workspace --locked check advisories licenses bans sources"
    deny_path_line = "      - rust/deny.toml\n" if include_deny_path and ws != "rust" else ""
    pr_block = ""
    if include_pr:
        pr_block = (
            "  pull_request:\n"
            "    paths:\n"
            f"      - {ws}/**\n"
            f"{deny_path_line}"
        )
    install_step = ""
    if include_install:
        install_step = (
            "      - name: cargo-deny from the flake's nixpkgs\n"
            "        working-directory: .\n"
            "        run: |\n"
            "          path=$(nix build --no-link --print-out-paths --inputs-from . nixpkgs#cargo-deny)\n"
            '          echo "$path/bin" >> "$GITHUB_PATH"\n'
        )
    return (
        f"name: Test {ws}\n"
        "on:\n"
        "  push:\n"
        "    paths:\n"
        f"      - {ws}/**\n"
        f"{deny_path_line}"
        f"{pr_block}"
        "jobs:\n"
        "  check:\n"
        "    runs-on: ubuntu-24.04\n"
        "    defaults:\n"
        "      run:\n"
        f"        working-directory: {ws}\n"
        "    steps:\n"
        "      - uses: actions/checkout@v7\n"
        f"{install_step}"
        "      - name: cargo-deny\n"
        "        run: |\n"
        f"          {deny_cmd}\n"
    )


def make_good_repo(base: pathlib.Path) -> pathlib.Path:
    write_file(base / "rust/Cargo.toml", '[workspace]\nmembers = ["crates/brulion-*"]\n')
    write_file(base / "rust/deny.toml", VALID_DENY_TOML)
    write_file(
        base / "rust/crates/brulion-core/Cargo.toml",
        '[package]\nname = "brulion-core"\n\n[lints]\nworkspace = true\n',
    )
    write_file(base / "rust/crates/brulion-core/src/lib.rs", "#![forbid(unsafe_code)]\n")
    write_file(
        base / "rust/crates/brulion-platform-linux/Cargo.toml",
        '[package]\nname = "brulion-platform-linux"\n',
    )
    write_file(base / "rust/crates/brulion-platform-linux/src/lib.rs", "pub fn ok() {}\n")
    # Archived workspace must be ignored.
    write_file(base / "rust/atrament/Cargo.toml", '[workspace]\nmembers = []\n')

    write_file(
        base / "src-tauri/Cargo.toml",
        '[package]\nname = "brulion"\n\n[workspace]\nmembers = ["plugins/brulion-android"]\n',
    )
    write_file(base / "src-wasm/Cargo.toml", '[package]\nname = "brulion-wasm"\n\n[workspace]\n')
    write_file(base / "plugins/Cargo.toml", '[workspace]\nmembers = ["brulion-plugin-sdk"]\n')

    write_file(base / ".github/workflows/rust.yml", make_workflow("rust", include_pr=False))
    write_file(base / ".github/workflows/tauri.yml", make_workflow("src-tauri"))
    write_file(base / ".github/workflows/wasm-shell.yml", make_workflow("src-wasm"))
    write_file(base / ".github/workflows/plugins.yml", make_workflow("plugins"))
    return base


with tempfile.TemporaryDirectory() as tmpdir:
    tmp = pathlib.Path(tmpdir)

    # 1. Clean baseline passes.
    repo = make_good_repo(tmp / "good")
    probs = checker.check_repo(repo)
    expect("valid repo with all 4 workspaces covered passes", probs == [], str(probs))

    # 2. R11 core crate checks still work.
    repo = make_good_repo(tmp / "r11")
    write_file(repo / "rust/crates/brulion-core/src/lib.rs", "pub fn unsafe_allowed() {}\n")
    write_file(repo / "rust/crates/brulion-core/Cargo.toml", '[package]\nname = "brulion-core"\n')
    probs = checker.check_repo(repo)
    expect("missing #![forbid(unsafe_code)] fails", any("forbid(unsafe_code)" in p for p in probs), str(probs))
    expect("missing [lints] workspace = true fails", any("workspace = true" in p for p in probs), str(probs))

    # 3. Removing cargo-deny from each workspace workflow fails.
    for ws, wf_rel in checker.CARGO_DENY_WORKSPACES:
        repo = make_good_repo(tmp / f"removed-{ws}")
        write_file(repo / wf_rel, make_workflow(ws, deny_cmd="cargo test --workspace"))
        probs = checker.check_repo(repo)
        expect(f"removing cargo deny from {wf_rel} fails", any(wf_rel in p and ws in p for p in probs), str(probs))

    # 4. Commented-out cargo-deny does not satisfy the check.
    repo = make_good_repo(tmp / "commented")
    write_file(
        repo / ".github/workflows/plugins.yml",
        make_workflow(
            "plugins",
            deny_cmd="# cargo deny --config ../rust/deny.toml --workspace check advisories licenses bans sources\necho ok",
        ),
    )
    probs = checker.check_repo(repo)
    expect("commented-out cargo deny fails", any("plugins.yml" in p for p in probs), str(probs))

    # 5. Omitting `advisories` (or any other check) fails.
    repo = make_good_repo(tmp / "no-advisories")
    write_file(
        repo / ".github/workflows/rust.yml",
        make_workflow("rust", deny_cmd="cargo deny --config deny.toml --workspace check licenses bans sources", include_pr=False),
    )
    probs = checker.check_repo(repo)
    expect("omitting `advisories` fails", any("advisories" in p and "rust.yml" in p for p in probs), str(probs))

    # 6. Omitting `--config ../rust/deny.toml` on non-rust workspaces fails.
    repo = make_good_repo(tmp / "no-config")
    write_file(
        repo / ".github/workflows/wasm-shell.yml",
        make_workflow("src-wasm", deny_cmd="cargo deny --workspace check advisories licenses bans sources"),
    )
    probs = checker.check_repo(repo)
    expect(
        "omitting `--config ../rust/deny.toml` fails",
        any("wasm-shell.yml" in p and "rust/deny.toml" in p for p in probs),
        str(probs),
    )

    # 7. Omitting `--workspace` on multi-member non-virtual workspace (`src-tauri`) fails.
    repo = make_good_repo(tmp / "no-workspace-flag")
    write_file(
        repo / ".github/workflows/tauri.yml",
        make_workflow("src-tauri", deny_cmd="cargo deny --config ../rust/deny.toml check advisories licenses bans sources"),
    )
    probs = checker.check_repo(repo)
    expect(
        "omitting `--workspace` for src-tauri fails",
        any("tauri.yml" in p and "--workspace" in p for p in probs),
        str(probs),
    )

    # 8. Running cargo deny without installing cargo-deny in that job fails.
    repo = make_good_repo(tmp / "no-install")
    write_file(
        repo / ".github/workflows/plugins.yml",
        make_workflow("plugins", include_install=False),
    )
    probs = checker.check_repo(repo)
    expect(
        "running cargo deny without installing cargo-deny fails",
        any("plugins.yml" in p and "without installing" in p for p in probs),
        str(probs),
    )

    # 9. Missing `rust/deny.toml` in workflow path triggers fails.
    repo = make_good_repo(tmp / "no-path-trigger")
    write_file(
        repo / ".github/workflows/tauri.yml",
        make_workflow("src-tauri", include_deny_path=False),
    )
    probs = checker.check_repo(repo)
    expect(
        "missing rust/deny.toml in push and pull_request paths fails",
        any("on.push.paths" in p for p in probs) and any("on.pull_request.paths" in p for p in probs),
        str(probs),
    )

    # 10. Unregistered extra active Cargo workspace fails.
    repo = make_good_repo(tmp / "extra-ws")
    write_file(repo / "tools-extra/Cargo.toml", '[workspace]\nmembers = []\n')
    probs = checker.check_repo(repo)
    expect(
        "unregistered active Cargo workspace fails",
        any("tools-extra/Cargo.toml" in p for p in probs),
        str(probs),
    )

    # 11. Weakened rust/deny.toml policy fails.
    repo = make_good_repo(tmp / "weak-deny")
    write_file(repo / "rust/deny.toml", VALID_DENY_TOML.replace('yanked = "deny"', 'yanked = "warn"'))
    probs = checker.check_repo(repo)
    expect("yanked != deny in rust/deny.toml fails", any("yanked" in p for p in probs), str(probs))

    # 12. Root-relative `--manifest-path` invocation is also accepted.
    repo = make_good_repo(tmp / "manifest-path")
    write_file(
        repo / ".github/workflows/plugins.yml",
        (
            "name: Plugins\n"
            "on:\n"
            "  push:\n"
            "    paths:\n"
            "      - plugins/**\n"
            "      - rust/deny.toml\n"
            "jobs:\n"
            "  plugins:\n"
            "    runs-on: ubuntu-24.04\n"
            "    steps:\n"
            "      - uses: actions/checkout@v7\n"
            "      - name: cargo-deny\n"
            "        run: |\n"
            "          nix build --no-link --print-out-paths --inputs-from . nixpkgs#cargo-deny\n"
            "          cargo deny --manifest-path plugins/Cargo.toml --config rust/deny.toml --workspace check advisories licenses bans sources\n"
        ),
    )
    probs = checker.check_repo(repo)
    expect("root-relative --manifest-path invocation passes", probs == [], str(probs))

# 13. Real repository check via CLI subprocess.
proc = subprocess.run([sys.executable, str(SCRIPT), str(ROOT)], capture_output=True, text=True)
expect("real repository passes scripts/rust-bridge-check.py", proc.returncode == 0, proc.stdout.strip() or proc.stderr.strip())

print()
if failed:
    print(f"Totals: {failed} failed")
    sys.exit(1)
print("Totals: all passed")
