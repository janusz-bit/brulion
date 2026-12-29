#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Tests scripts/rust-bridge-check.py on synthetic repositories and the real repository.

Verifies R11 (core crate `#![forbid(unsafe_code)]` and workspace lints), R13 (`cargo-deny`
coverage including `advisories`, `licenses`, `bans`, `sources` across all four Cargo workspaces
`rust/`, `src-tauri/`, `src-wasm/`, `plugins/` and their CI workflows), workspace dependency
allowlist enforcement (all external deps in `rust/crates/brulion-*/Cargo.toml` use `.workspace = true`),
and the monotonic `brulion-qt*` shim dependency ratchet across `rust/crates/brulion-*`, `src-tauri/`,
and `src-wasm/`.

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
allow = ["Apache-2.0", "MIT"]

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


EMPTY_QT_SHIM_ALLOWLIST: dict[str, tuple[str, ...]] = {shim: () for shim in checker.QT_SHIM_NAMES}

# Check real allowlist invariants directly.
expect(
    "QT_SHIM_ALLOWLIST covers exact 5 shims",
    set(checker.QT_SHIM_ALLOWLIST) == set(checker.QT_SHIM_NAMES),
    str(sorted(checker.QT_SHIM_ALLOWLIST)),
)
expect(
    "QT_SHIM_ALLOWLIST entries are sorted and duplicate-free",
    all(list(v) == sorted(set(v)) for v in checker.QT_SHIM_ALLOWLIST.values()),
)
expect(
    "brulion-qsettings stays restricted to its 4 legacy migration/settings carriers",
    checker.QT_SHIM_ALLOWLIST["brulion-qsettings"]
    == (
        "rust/crates/brulion-cli",
        "rust/crates/brulion-cli-serve",
        "rust/crates/brulion-ipc",
        "src-tauri",
    ),
    str(checker.QT_SHIM_ALLOWLIST["brulion-qsettings"]),
)

with tempfile.TemporaryDirectory() as tmpdir:
    tmp = pathlib.Path(tmpdir)

    # 1. Clean baseline passes.
    repo = make_good_repo(tmp / "good")
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect("valid repo with all 4 workspaces covered passes", probs == [], str(probs))

    # 2. R11 core crate checks still work.
    repo = make_good_repo(tmp / "r11")
    write_file(repo / "rust/crates/brulion-core/src/lib.rs", "pub fn unsafe_allowed() {}\n")
    write_file(repo / "rust/crates/brulion-core/Cargo.toml", '[package]\nname = "brulion-core"\n')
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect("missing #![forbid(unsafe_code)] fails", any("forbid(unsafe_code)" in p for p in probs), str(probs))
    expect("missing [lints] workspace = true fails", any("workspace = true" in p for p in probs), str(probs))

    # 3. Removing cargo-deny from each workspace workflow fails.
    for ws, wf_rel in checker.CARGO_DENY_WORKSPACES:
        repo = make_good_repo(tmp / f"removed-{ws}")
        write_file(repo / wf_rel, make_workflow(ws, deny_cmd="cargo test --workspace"))
        probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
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
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect("commented-out cargo deny fails", any("plugins.yml" in p for p in probs), str(probs))

    # 5. Omitting `advisories` (or any other check) fails.
    repo = make_good_repo(tmp / "no-advisories")
    write_file(
        repo / ".github/workflows/rust.yml",
        make_workflow("rust", deny_cmd="cargo deny --config deny.toml --workspace check licenses bans sources", include_pr=False),
    )
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect("omitting `advisories` fails", any("advisories" in p and "rust.yml" in p for p in probs), str(probs))

    # 6. Omitting `--config ../rust/deny.toml` on non-rust workspaces fails.
    repo = make_good_repo(tmp / "no-config")
    write_file(
        repo / ".github/workflows/wasm-shell.yml",
        make_workflow("src-wasm", deny_cmd="cargo deny --workspace check advisories licenses bans sources"),
    )
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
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
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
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
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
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
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect(
        "missing rust/deny.toml in push and pull_request paths fails",
        any("on.push.paths" in p for p in probs) and any("on.pull_request.paths" in p for p in probs),
        str(probs),
    )

    # 10. Unregistered extra active Cargo workspace fails.
    repo = make_good_repo(tmp / "extra-ws")
    write_file(repo / "tools-extra/Cargo.toml", '[workspace]\nmembers = []\n')
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect(
        "unregistered active Cargo workspace fails",
        any("tools-extra/Cargo.toml" in p for p in probs),
        str(probs),
    )

    # 11. Weakened rust/deny.toml policy fails.
    repo = make_good_repo(tmp / "weak-deny")
    write_file(repo / "rust/deny.toml", VALID_DENY_TOML.replace('yanked = "deny"', 'yanked = "warn"'))
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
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
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect("root-relative --manifest-path invocation passes", probs == [], str(probs))

    # 13. Workspace dependency allowlist: `.workspace = true` and internal sibling `path` pass.
    repo = make_good_repo(tmp / "deps-ok")
    write_file(
        repo / "rust/Cargo.toml",
        '[workspace]\nmembers = ["crates/brulion-*"]\n\n'
        '[workspace.dependencies]\nserde = "1"\nproptest = "1"\nrustix = "1"\n',
    )
    write_file(
        repo / "rust/crates/brulion-util/Cargo.toml",
        '[package]\nname = "brulion-util"\n\n[lints]\nworkspace = true\n',
    )
    write_file(repo / "rust/crates/brulion-util/src/lib.rs", "#![forbid(unsafe_code)]\n")
    write_file(
        repo / "rust/crates/brulion-core/Cargo.toml",
        '[package]\nname = "brulion-core"\n\n'
        '[dependencies]\nserde = { workspace = true, features = ["derive"] }\n'
        'brulion-util = { path = "../brulion-util" }\n\n'
        '[dev-dependencies]\nproptest.workspace = true\n'
        'brulion-core = { path = ".", features = [] }\n\n'
        "[target.'cfg(unix)'.dependencies]\nrustix.workspace = true\n\n"
        "[lints]\nworkspace = true\n",
    )
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect("valid .workspace = true and internal sibling path deps pass", probs == [], str(probs))

    # 14. External dependency with direct version string in [dependencies] fails.
    repo = make_good_repo(tmp / "deps-direct-version")
    write_file(
        repo / "rust/crates/brulion-core/Cargo.toml",
        '[package]\nname = "brulion-core"\n\n'
        '[dependencies]\nserde = "1"\n\n'
        "[lints]\nworkspace = true\n",
    )
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect(
        "direct version dependency in [dependencies] fails",
        any("[dependencies].serde" in p and "workspace = true" in p for p in probs),
        str(probs),
    )

    # 15. External dependency in [dev-dependencies], [build-dependencies], and [target.*.dependencies] fails.
    repo = make_good_repo(tmp / "deps-all-sections")
    write_file(
        repo / "rust/crates/brulion-core/Cargo.toml",
        '[package]\nname = "brulion-core"\n\n'
        '[dev-dependencies]\ntempfile = { version = "3" }\n\n'
        '[build-dependencies]\ncc = "1"\n\n'
        "[target.'cfg(unix)'.dependencies]\nlibc = { workspace = false, version = \"0.2\" }\n\n"
        "[lints]\nworkspace = true\n",
    )
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect(
        "direct dep in [dev-dependencies] fails",
        any("[dev-dependencies].tempfile" in p for p in probs),
        str(probs),
    )
    expect(
        "direct dep in [build-dependencies] fails",
        any("[build-dependencies].cc" in p for p in probs),
        str(probs),
    )
    expect(
        "direct dep in [target.*.dependencies] with workspace = false fails",
        any("target.cfg(unix).dependencies" in p and "libc" in p for p in probs),
        str(probs),
    )

    # 16. Git dependency and path escaping rust/crates/brulion-* fail.
    repo = make_good_repo(tmp / "deps-git-and-escape-path")
    write_file(
        repo / "rust/crates/brulion-core/Cargo.toml",
        '[package]\nname = "brulion-core"\n\n'
        '[dependencies]\nfoo = { git = "https://example.com/foo.git" }\n'
        'vendor = { path = "../../../outside" }\n'
        'hybrid = { path = "../brulion-core", version = "0.1" }\n\n'
        "[lints]\nworkspace = true\n",
    )
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect("git dependency fails", any("[dependencies].foo" in p for p in probs), str(probs))
    expect(
        "path dependency escaping rust/crates/brulion-* fails",
        any("[dependencies].vendor" in p and "escapes" in p for p in probs),
        str(probs),
    )
    expect(
        "path dependency combined with version fails",
        any("[dependencies].hybrid" in p and "version" in p for p in probs),
        str(probs),
    )

    # 17. workspace = true referencing an undeclared workspace dependency fails.
    repo = make_good_repo(tmp / "deps-undeclared-ws")
    write_file(
        repo / "rust/Cargo.toml",
        '[workspace]\nmembers = ["crates/brulion-*"]\n\n[workspace.dependencies]\nserde = "1"\n',
    )
    write_file(
        repo / "rust/crates/brulion-core/Cargo.toml",
        '[package]\nname = "brulion-core"\n\n'
        "[dependencies]\nmissing-dep.workspace = true\n\n"
        "[lints]\nworkspace = true\n",
    )
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect(
        "workspace = true missing from [workspace.dependencies] fails",
        any("missing-dep" in p and "[workspace.dependencies]" in p for p in probs),
        str(probs),
    )

    # 18. Qt shim ratchet: allowlisted dependency passes cleanly.
    repo = make_good_repo(tmp / "qt-ok")
    write_file(
        repo / "rust/Cargo.toml",
        '[workspace]\nmembers = ["crates/brulion-*"]\n\n'
        '[workspace.dependencies]\nbrulion-qt = { path = "crates/brulion-qt" }\n',
    )
    write_file(
        repo / "rust/crates/brulion-core/Cargo.toml",
        '[package]\nname = "brulion-core"\n\n'
        "[dependencies]\nbrulion-qt.workspace = true\n\n"
        "[lints]\nworkspace = true\n",
    )
    probs = checker.check_repo(
        repo,
        qt_shim_allowlist={**EMPTY_QT_SHIM_ALLOWLIST, "brulion-qt": ("rust/crates/brulion-core",)},
    )
    expect("allowlisted brulion-qt dependency passes", probs == [], str(probs))

    # 19. Qt shim ratchet: un-allowlisted dependencies in rust/crates, src-tauri, and src-wasm fail.
    repo = make_good_repo(tmp / "qt-new")
    write_file(
        repo / "rust/crates/brulion-core/Cargo.toml",
        '[package]\nname = "brulion-core"\n\n'
        "[dependencies]\nbrulion-qt.workspace = true\n\n"
        "[lints]\nworkspace = true\n",
    )
    write_file(
        repo / "src-wasm/Cargo.toml",
        '[package]\nname = "brulion-wasm"\n\n[workspace]\n\n'
        '[dependencies]\nbrulion-qsettings = { path = "../rust/crates/brulion-qsettings" }\n',
    )
    probs = checker.check_qt_shim_ratchet(repo, allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect(
        "new un-allowlisted brulion-qt dep in rust/crates fails",
        any("rust/crates/brulion-core/Cargo.toml" in p and "brulion-qt" in p and "un-allowlisted" in p for p in probs),
        str(probs),
    )
    expect(
        "new un-allowlisted brulion-qsettings dep in src-wasm fails",
        any("src-wasm/Cargo.toml" in p and "brulion-qsettings" in p and "un-allowlisted" in p for p in probs),
        str(probs),
    )

    # 20. Qt shim ratchet: stale allowlist entries (removed dep and deleted crate) fail.
    repo = make_good_repo(tmp / "qt-stale")
    probs = checker.check_qt_shim_ratchet(
        repo,
        allowlist={
            **EMPTY_QT_SHIM_ALLOWLIST,
            "brulion-qt": ("rust/crates/brulion-core", "rust/crates/brulion-deleted"),
        },
    )
    expect(
        "stale allowlist entry for crate without shim dep fails",
        any("stale" in p and "rust/crates/brulion-core" in p and "brulion-qt" in p for p in probs),
        str(probs),
    )
    expect(
        "stale allowlist entry for removed crate fails",
        any("stale" in p and "rust/crates/brulion-deleted" in p and "brulion-qt" in p for p in probs),
        str(probs),
    )

    # 21. Qt shim ratchet: workspace-inherited aliases, plain path aliases, dev, build, and target deps.
    repo = make_good_repo(tmp / "qt-variants")
    write_file(
        repo / "rust/Cargo.toml",
        '[workspace]\nmembers = ["crates/brulion-*"]\n\n'
        "[workspace.dependencies]\n"
        'legacy-str = { package = "brulion-qt", path = "crates/brulion-qt" }\n'
        'json-path-only = { path = "crates/brulion-qtjson" }\n'
        'brulion-qxml = { path = "crates/brulion-qxml" }\n'
        'cfg-shim = { package = "brulion_qsettings", path = "crates/legacy-ini" }\n',
    )
    write_file(
        repo / "rust/crates/brulion-core/Cargo.toml",
        '[package]\nname = "brulion-core"\n\n'
        "[dependencies]\n"
        "legacy-str.workspace = true\n\n"
        "[dev-dependencies]\n"
        "json-path-only = { workspace = true, optional = false }\n\n"
        "[build-dependencies]\n"
        "brulion-qxml = { workspace = true }\n\n"
        "[target.'cfg(unix)'.dev-dependencies]\n"
        "cfg-shim.workspace = true\n\n"
        "[lints]\nworkspace = true\n",
    )
    write_file(
        repo / "src-wasm/Cargo.toml",
        '[package]\nname = "brulion-wasm"\n\n[workspace]\n\n'
        "[dependencies]\n"
        'url_shim = { package = "brulion-qurl", path = "../rust/crates/brulion-qurl" }\n',
    )
    probs = checker.check_qt_shim_ratchet(repo, allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    for shim, marker in (
        ("brulion-qt", "[dependencies].legacy-str"),
        ("brulion-qtjson", "[dev-dependencies].json-path-only"),
        ("brulion-qxml", "[build-dependencies].brulion-qxml"),
        ("brulion-qsettings", "[target.cfg(unix).dev-dependencies].cfg-shim"),
        ("brulion-qurl", "[dependencies].url_shim"),
    ):
        expect(
            f"Qt shim ratchet catches {shim} via {marker}",
            any(shim in p and marker in p for p in probs),
            str(probs),
        )

    # 21b. Qt shim ratchet: invalid rust/Cargo.toml returns parse error without bogus stale errors.
    repo = make_good_repo(tmp / "qt-bad-ws-toml")
    write_file(repo / "rust/Cargo.toml", "[workspace\nbroken")
    probs = checker.check_qt_shim_ratchet(
        repo,
        allowlist={**EMPTY_QT_SHIM_ALLOWLIST, "brulion-qt": ("rust/crates/brulion-core",)},
    )
    expect(
        "invalid rust/Cargo.toml reported without bogus stale error",
        any("rust/Cargo.toml: invalid TOML" in p for p in probs) and not any("stale" in p for p in probs),
        str(probs),
    )

    # 22. Qt shim ratchet: invalid allowlist metadata (unsorted, duplicate, unknown shim) fails.
    repo = make_good_repo(tmp / "qt-bad-allowlist")
    probs = checker.check_qt_shim_ratchet(
        repo,
        allowlist={
            "brulion-qt": ("src-tauri", "rust/crates/brulion-core", "src-tauri"),
            "brulion-not-a-shim": (),
        },
    )
    expect(
        "unsorted/duplicate QT_SHIM_ALLOWLIST entry fails",
        any("sorted and duplicate-free" in p and "brulion-qt" in p for p in probs),
        str(probs),
    )
    expect(
        "unknown shim key in QT_SHIM_ALLOWLIST fails",
        any("unknown Qt shim key" in p and "brulion-not-a-shim" in p for p in probs),
        str(probs),
    )

    # 23. Qt shim ratchet: invalid TOML in allowlisted crate reports TOML error without bogus stale error.
    repo = make_good_repo(tmp / "qt-bad-toml")
    write_file(repo / "rust/crates/brulion-core/Cargo.toml", "[dependencies\nbroken")
    probs = checker.check_qt_shim_ratchet(
        repo,
        allowlist={**EMPTY_QT_SHIM_ALLOWLIST, "brulion-qt": ("rust/crates/brulion-core",)},
    )
    expect(
        "invalid TOML reported without bogus stale error",
        any("invalid TOML" in p for p in probs) and not any("stale" in p for p in probs),
        str(probs),
    )

    # 23b. Parallel step groups: cargo-deny install inside `parallel:` is recognised per sub-step.
    repo = make_good_repo(tmp / "parallel-install")
    write_file(
        repo / ".github/workflows/rust.yml",
        """name: Rust
on:
  push:
    paths:
      - rust/**
jobs:
  rust:
    defaults:
      run:
        working-directory: rust
    steps:
      - parallel:
          - name: Free space
            working-directory: .
            run: echo free
          - name: Install cargo-deny and mold
            working-directory: .
            run: |
              nix build --no-link --print-out-paths --inputs-from . \\
                nixpkgs#cargo-deny nixpkgs#mold-unwrapped
          - name: Rust
            working-directory: .
            run: scripts/rust-setup.sh
      - name: Check
        run: cargo deny --config deny.toml --workspace check advisories licenses bans sources
""",
    )
    probs = checker.check_repo(repo, qt_shim_allowlist=EMPTY_QT_SHIM_ALLOWLIST)
    expect("cargo-deny installed inside a parallel: step passes", probs == [], str(probs))

# 24. Real repository check via CLI subprocess (exercises full QT_SHIM_ALLOWLIST).
proc = subprocess.run([sys.executable, str(SCRIPT), str(ROOT)], capture_output=True, text=True)
expect("real repository passes scripts/rust-bridge-check.py", proc.returncode == 0, proc.stdout.strip() or proc.stderr.strip())

print()
if failed:
    print(f"Totals: {failed} failed")
    sys.exit(1)
print("Totals: all passed")
