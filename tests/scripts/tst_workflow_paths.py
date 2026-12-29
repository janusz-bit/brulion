#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Tests that the workflows building the browser WebAssembly edition start when anything it
compiles changes.

`src-wasm/` (docs/WASM.md) compiles `brulion-app-shell` and, through it, dozens of `brulion-*`
crates of the `rust/` workspace for `wasm32-unknown-unknown`. No other workflow targets that, so a
change to a core crate (a dependency that does not build for wasm32, a stale `src-wasm/Cargo.lock`)
would merge green on rust.yml and tauri.yml and break the browser build on main. Checked here:

  * every local crate reachable from `src-wasm` (from `cargo metadata`'s resolve graph) and the
    `rust/` workspace's Cargo.toml / Cargo.lock start wasm-shell.yml (push and pull_request) and
    web-e2e.yml (push to main and pull_request, calling wasm-pages.yml without duplicating it);
  * web-e2e.yml also starts on its own test harness (tests/web/lib/**, tests/web/package*.json,
    scripts/web-test.sh, scripts/wasm-web-pack.sh) and on wasm-pages.yml, which it calls;
  * clipper.yml (push and pull_request) starts on every local crate brulion-clipper reaches, on
    the crates brulion-cli's native messaging entry (src/run.rs, src/commands/clip.rs) uses, on
    brulion-cli itself, the extension, its E2E/pack scripts and on itself;
  * integration-sync.yml (push and pull_request) starts on every local crate brulion-cli-rs and
    the live tests it runs (brulion-caldav, brulion-sync, brulion-app-io with their dev
    dependencies) reach, on the scripts it runs and on itself;
  * wasm-shell.yml runs this test, and starts when it changes;
  * the GitHub Actions path-filter matcher used here (`*`, `**`, `?`, `[...]`, `!` negation,
    last match wins), on its own cases.

Needs PyYAML and cargo. Usage: tests/scripts/tst_workflow_paths.py [repository root]
"""

import json
import pathlib
import re
import subprocess
import sys

try:
    import yaml
except ImportError:
    print("tst_workflow_paths: PyYAML is missing (nix shell nixpkgs#python3Packages.pyyaml)", file=sys.stderr)
    sys.exit(2)

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]).resolve()
WORKFLOWS = ROOT / ".github" / "workflows"

failed = 0


def expect(what: str, ok: object) -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        print(f"FAIL!  : {what}")
        failed += 1


# --- GitHub Actions filter patterns -----------------------------------------------------------------
# https://docs.github.com/actions/reference/workflow-syntax-for-github-actions#filter-pattern-cheat-sheet
# `*` matches any characters but `/`, `**` any characters, `?` zero or one of the preceding character,
# `+` one or more of it, `[...]` one character of a class; a leading `!` negates, the last matching
# pattern decides.


def glob_regex(pattern: str) -> "re.Pattern[str] | None":
    """The regex of one (non-negated) filter pattern; None for an empty one, which matches nothing."""
    if not pattern:
        return None
    out = []
    i = 0
    while i < len(pattern):
        c = pattern[i]
        if pattern.startswith("**", i):
            # `**` spans slashes; `dir/**` needs something after `dir/`, as on GitHub.
            i += 2
            if pattern.startswith("/", i) and out and out[-1].endswith("/"):
                # `a/**/b` matches `a/b` too.
                i += 1
                out.append("(?:.*/)?")
            else:
                out.append(".*")
            continue
        if c == "*":
            out.append("[^/]*")
        elif c in "?+" and out:
            out[-1] = f"(?:{out[-1]}){c}"
        elif c == "[":
            end = pattern.find("]", i + 1)
            if end == -1:
                out.append(re.escape(c))  # an unclosed class is a literal `[`
            else:
                body = pattern[i + 1 : end]
                out.append("[" + re.sub(r"([\\\]^])", r"\\\1", body) + "]" if body else re.escape("[]"))
                i = end
        else:
            out.append(re.escape(c))
        i += 1
    return re.compile("".join(out), re.DOTALL)


def paths_match(patterns: "list[str] | None", path: str) -> bool:
    """Whether a change to `path` passes a `paths` filter (None: no filter, everything passes)."""
    if patterns is None:
        return True
    hit = False
    for raw in patterns:
        if not isinstance(raw, str):
            continue
        negated = raw.startswith("!")
        rx = glob_regex(raw[1:] if negated else raw)
        if rx is not None and rx.fullmatch(path):
            hit = not negated
    return hit


def trigger_matches(trigger: object, path: str) -> bool:
    """Whether a change to `path` starts an event trigger (`push` / `pull_request` mapping)."""
    if trigger is None:  # `pull_request:` with nothing under it
        return True
    if not isinstance(trigger, dict):
        return False
    if "paths" in trigger:
        return paths_match(trigger["paths"], path)
    if "paths-ignore" in trigger:
        return not paths_match(trigger["paths-ignore"], path)
    return True


def branch_allowed(trigger: object, branch: str) -> bool:
    if trigger is None:
        return True
    if not isinstance(trigger, dict):
        return False
    if "branches" in trigger:
        return paths_match(trigger["branches"], branch)
    if "branches-ignore" in trigger:
        return not paths_match(trigger["branches-ignore"], branch)
    return True


# --- the matcher on its own -------------------------------------------------------------------------
for patterns, path, want in [
    (["rust/crates/**"], "rust/crates/brulion-vault/src/lib.rs", True),
    (["rust/crates/**"], "rust/crates", False),
    (["rust/crates/**"], "rust/Cargo.toml", False),
    (["rust/*.toml"], "rust/Cargo.toml", True),
    (["rust/*.toml"], "rust/crates/x/Cargo.toml", False),
    (["**/Cargo.toml"], "src-wasm/Cargo.toml", True),
    (["rust/**/lib.rs"], "rust/lib.rs", True),
    (["tests/web/package*.json"], "tests/web/package-lock.json", True),
    (["tests/web/package*.json"], "tests/web/lib/package.json", False),
    (["rust/crates/**", "!rust/crates/atrament-*/**"], "rust/crates/atrament-ui/src/lib.rs", False),
    (["rust/crates/**", "!rust/crates/atrament-*/**"], "rust/crates/brulion-vault/src/lib.rs", True),
    (["!rust/crates/**", "rust/crates/brulion-vault/**"], "rust/crates/brulion-vault/src/lib.rs", True),
    (["!rust/**"], "rust/Cargo.lock", False),
    (["Notatki/**"], "Notatki/Żółw ąćęłńóśźż.md", True),
    (["Notatki/Ż*.md"], "Notatki/Żółw.md", True),
    (["Notatki/Ż*.md"], "Notatki/Zolw.md", False),
    (["docs/v[0-9].md"], "docs/v7.md", True),
    (["docs/v[0-9].md"], "docs/vx.md", False),
    (["docs/v[.md"], "docs/v[.md", True),  # unclosed class: a literal bracket
    (["a.b"], "aXb", False),  # `.` is literal
    (["docs?.md"], "doc.md", True),
    (["docs?.md"], "docs.md", True),
    ([""], "", False),  # an empty pattern matches nothing
    ([""], "rust/Cargo.lock", False),
    ([], "rust/Cargo.lock", False),
    ([None, 7, "rust/**"], "rust/Cargo.lock", True),  # malformed entries are ignored
    (None, "anything", True),
]:
    expect(f"matcher: {patterns!r} {'matches' if want else 'does not match'} {path!r}", paths_match(patterns, path) is want)

expect("matcher: an empty pull_request trigger starts on any path", trigger_matches(None, "x/y"))
expect("matcher: paths-ignore keeps other paths", trigger_matches({"paths-ignore": ["docs/**"]}, "rust/Cargo.lock"))
expect("matcher: paths-ignore drops its paths", not trigger_matches({"paths-ignore": ["docs/**"]}, "docs/a.md"))
expect("matcher: branches-ignore [release] lets main through", branch_allowed({"branches-ignore": ["release"]}, "main"))
expect("matcher: branches [main] keeps feature branches out", not branch_allowed({"branches": ["main"]}, "t3/x"))


# --- crates src-wasm compiles -----------------------------------------------------------------------
def metadata(manifest: str) -> dict:
    """`cargo metadata` of the workspace of `manifest` (relative to ROOT)."""
    cmd = [
        "cargo",
        "metadata",
        "--manifest-path",
        str(ROOT / manifest),
        "--format-version",
        "1",
        "--locked",
    ]
    try:
        meta = json.loads(subprocess.run(cmd, check=True, capture_output=True, text=True).stdout)
    except FileNotFoundError:
        print("tst_workflow_paths: cargo is missing (nix develop)", file=sys.stderr)
        sys.exit(2)
    except subprocess.CalledProcessError as err:
        print(f"tst_workflow_paths: {' '.join(cmd)} failed:\n{err.stderr}", file=sys.stderr)
        sys.exit(2)
    return meta


def local_crates() -> "list[pathlib.Path]":
    """Directories (relative to ROOT) of every local package reachable from src-wasm's root."""
    meta = metadata("src-wasm/Cargo.toml")
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    seen, todo = set(), [meta["resolve"]["root"]]
    while todo:
        pid = todo.pop()
        if pid in seen:
            continue
        seen.add(pid)
        todo.extend(dep["pkg"] for dep in nodes[pid]["deps"])
    dirs = []
    for pid in seen:
        pkg = packages[pid]
        if pkg.get("source") is not None:
            continue
        manifest = pathlib.Path(pkg["manifest_path"]).resolve()
        try:
            dirs.append(manifest.parent.relative_to(ROOT))
        except ValueError:
            continue  # a path dependency outside the repository is not ours to filter
    return sorted(dirs)


def representative(crate: pathlib.Path) -> str:
    for name in ("src/lib.rs", "src/main.rs", "Cargo.toml"):
        if (ROOT / crate / name).is_file():
            return (crate / name).as_posix()
    return (crate / "Cargo.toml").as_posix()


crates = local_crates()
crate_names = {c.name for c in crates}
expect(f"cargo metadata finds the crates src-wasm compiles ({len(crates)} local)", len(crates) > 10)
for name in ("src-wasm", "brulion-app-shell", "brulion-vault", "brulion-markdown", "brulion-crypto"):
    expect(f"{name} is among them", name in crate_names)

# Path dependencies that belong to the rust/ workspace read its [workspace.dependencies] and lints.
shared = ["rust/Cargo.toml", "rust/Cargo.lock"]
paths = [representative(c) for c in crates] + [(c / "Cargo.toml").as_posix() for c in crates] + shared


def load(name: str) -> dict:
    doc = yaml.safe_load((WORKFLOWS / name).read_text(encoding="utf-8"))
    # YAML 1.1 reads the key `on` as the boolean true.
    doc["on"] = doc.pop(True) if True in doc else doc.get("on", {})
    return doc


def check(name: str, events: "list[str]", wanted: "list[str]") -> None:
    on = load(name)["on"]
    for event in events:
        trigger = on.get(event, False) if isinstance(on, dict) else False
        expect(f"{name}: has a {event} trigger", event in on)
        missed = [p for p in wanted if not trigger_matches(trigger, p)]
        expect(f"{name}: {event} starts on all {len(wanted)} paths" + (f" — misses {len(missed)}: {missed[:4]}{' …' if len(missed) > 4 else ''}" if missed else ""), not missed)


# --- wasm-shell.yml: the wasm32 lint, tests and cdylib ----------------------------------------------
shell = load("wasm-shell.yml")
expect(
    "wasm-shell.yml builds for wasm32-unknown-unknown",
    "wasm32-unknown-unknown" in (WORKFLOWS / "wasm-shell.yml").read_text(encoding="utf-8"),
)
check(
    "wasm-shell.yml",
    ["push", "pull_request"],
    paths + ["rust/deny.toml", ".github/workflows/wasm-shell.yml", "tests/scripts/tst_workflow_paths.py"],
)
expect("wasm-shell.yml: push runs on main", branch_allowed(shell["on"].get("push", False), "main"))
runs = [step.get("run", "") for job in shell["jobs"].values() for step in job.get("steps", [])]
expect("wasm-shell.yml runs tests/scripts/tst_workflow_paths.py", any("tests/scripts/tst_workflow_paths.py" in r for r in runs))

# --- web-e2e.yml: the bundle in Chromium -------------------------------------------------------------
e2e = load("web-e2e.yml")
harness = [
    "web/src/main.tsx",
    "web/package-lock.json",
    "src-wasm/src/lib.rs",
    "scripts/wasm-web-pack.sh",
    "scripts/web-test.sh",
    "tests/web/wasm-app.e2e.mjs",
    "tests/web/wasm-app-scanner.e2e.mjs",
    "tests/web/wasm-app.config.mjs",
    "tests/web/lib/wasm-app-config.mjs",
    "tests/web/lib/helper.mjs",
    "tests/web/package.json",
    "tests/web/package-lock.json",
    ".github/workflows/web-e2e.yml",
    ".github/workflows/wasm-pages.yml",
]
# Full transitive crate closure runs on push to main (and wasm-shell.yml checks wasm32 on every PR);
# PRs trigger web-e2e directly on browser-edition sources, brulion-app-shell, and its harness.
check("web-e2e.yml", ["push"], paths + harness)
check(
    "web-e2e.yml",
    ["pull_request"],
    harness
    + [
        "src-wasm/Cargo.toml",
        "rust/crates/brulion-app-shell/src/lib.rs",
        "rust/crates/brulion-app-shell/Cargo.toml",
        "rust/rust-toolchain.toml",
    ],
)
expect(
    "web-e2e.yml pull_request skips unrelated core crate changes (wasm-shell.yml checks wasm32; main runs full E2E)",
    not trigger_matches(e2e["on"].get("pull_request", False), "rust/crates/brulion-spell/src/lib.rs"),
)
expect(
    "web-e2e.yml runs after a push to main (or nightly)",
    branch_allowed(e2e["on"].get("push", False), "main") or "schedule" in e2e["on"],
)
expect(
    "web-e2e.yml does not run on pushes of every feature branch",
    not branch_allowed(e2e["on"].get("push", False), "t3/some-feature"),
)
expect("web-e2e.yml builds the bundle with wasm-pages.yml", any(
    job.get("uses") == "./.github/workflows/wasm-pages.yml" for job in e2e["jobs"].values()
))

# --- wasm-pages.yml: called by web-e2e.yml on pull requests (no duplicate standalone PR run) ---------
wasm_pages = load("wasm-pages.yml")
expect(
    "wasm-pages.yml has no standalone pull_request trigger (web-e2e.yml already calls it on PRs)",
    "pull_request" not in (wasm_pages["on"] if isinstance(wasm_pages["on"], dict) else {}),
)
check(
    "web-e2e.yml",
    ["pull_request"],
    [
        "src-wasm/src/lib.rs",
        "rust/crates/brulion-app-shell/src/lib.rs",
        "scripts/wasm-web-pack.sh",
        ".github/workflows/wasm-pages.yml",
        "web/scripts/wasm-verify.mjs",
        "web/src/rpc/wasmAutoBoot.ts",
    ],
)

# --- crates of the rust/ workspace a test runs ------------------------------------------------------
RUST = metadata("rust/Cargo.toml")
RUST_PACKAGES = {p["id"]: p for p in RUST["packages"] if p.get("source") is None}
RUST_BY_NAME = {p["name"]: pid for pid, p in RUST_PACKAGES.items()}
RUST_NODES = {n["id"]: n for n in RUST["resolve"]["nodes"]}


def rust_closure(roots: "list[str]", with_dev: "list[str]" = ()) -> "dict[str, pathlib.Path]":
    """Local crates (name -> directory relative to ROOT) that `roots` reach through normal and build
    dependencies; the dev dependencies of the crates in `with_dev` too (their tests run)."""
    seen: "dict[str, pathlib.Path]" = {}
    todo = [(RUST_BY_NAME[name], name in with_dev) for name in roots]
    while todo:
        pid, dev = todo.pop()
        pkg = RUST_PACKAGES.get(pid)
        if pkg is None or pkg["name"] in seen:
            continue  # a registry crate is not ours to filter
        seen[pkg["name"]] = pathlib.Path(pkg["manifest_path"]).resolve().parent.relative_to(ROOT)
        for dep in RUST_NODES[pid]["deps"]:
            kinds = {k.get("kind") for k in dep.get("dep_kinds", [])}
            if kinds == {"dev"} and not dev:
                continue
            todo.append((dep["pkg"], False))
    return seen


def crate_paths(closure: "dict[str, pathlib.Path]") -> "list[str]":
    return [representative(c) for c in closure.values()] + [(c / "Cargo.toml").as_posix() for c in closure.values()]


# --- clipper.yml: the extension with brulion-cli as its native messaging host -----------------------
# The browser starts brulion-cli; src/run.rs sends it to serve_clip_host (src/commands/clip.rs), which
# reads the frames with brulion-clipper and writes the note with the crates clip.rs uses.
CLI_SRC = ROOT / "rust" / "crates" / "brulion-cli" / "src"
host_uses = sorted({
    m.replace("_", "-")
    for f in (CLI_SRC / "run.rs", CLI_SRC / "commands" / "clip.rs")
    for m in re.findall(r"\b(brulion_[a-z0-9_]+)::", f.read_text(encoding="utf-8"))
} & set(RUST_BY_NAME))
expect(f"brulion-cli's native messaging entry uses brulion-clipper ({len(host_uses)} crates)", "brulion-clipper" in host_uses)
clipper_crates = rust_closure(host_uses)
for name in ("brulion-clipper", "brulion-markdown", "brulion-qtjson", "brulion-webpicture", "brulion-qurl", "brulion-io", "brulion-util"):
    expect(f"clipper.yml: {name} is among the {len(clipper_crates)} crates the clip host reaches", name in clipper_crates)
clipper_direct = [
    "rust/crates/brulion-clipper/src/lib.rs",
    "rust/crates/brulion-clipper/Cargo.toml",
    "rust/crates/brulion-cli/Cargo.toml",
    "rust/crates/brulion-cli/src/run.rs",
    "rust/crates/brulion-cli/src/commands/clip.rs",
    "clipper/manifest.json",
    "clipper/test/request.test.mjs",
    "tests/web/clipper.e2e.mjs",
    "tests/web/clipper.config.mjs",
    "tests/web/lib/servers.mjs",
    "tests/web/package.json",
    "tests/web/package-lock.json",
    "scripts/web-test.sh",
    "scripts/clipper-pack.sh",
    "tests/scripts/tst_clipper_pack.sh",
    ".github/workflows/clipper.yml",
]
check(
    "clipper.yml",
    ["push"],
    crate_paths(clipper_crates) + shared + ["rust/crates/brulion-cli/src/main.rs"] + clipper_direct,
)
check("clipper.yml", ["pull_request"], clipper_direct)
clipper_doc = load("clipper.yml")
expect(
    "clipper.yml pull_request skips unrelated transitive crate changes (push to main runs full closure)",
    not trigger_matches(clipper_doc["on"].get("pull_request", False), "rust/crates/brulion-calc/src/lib.rs"),
)

# --- integration-sync.yml: real Radicale and Syncthing ----------------------------------------------
# It builds brulion-cli-rs and runs the live tests of brulion-caldav (radicale_live), brulion-sync
# (syncthing_live) and brulion-app-io (conflicts) through the two scripts.
sync_text = (WORKFLOWS / "integration-sync.yml").read_text(encoding="utf-8")
# scripts/rust-setup.sh only installs the pinned toolchain, as in every Rust workflow.
sync_scripts = sorted(set(re.findall(r"scripts/[A-Za-z0-9_./-]+\.sh", sync_text)) - {"scripts/rust-setup.sh"})
expect(f"integration-sync.yml runs its scripts ({sync_scripts})", len(sync_scripts) >= 2)
tested = sorted({
    name
    for script in sync_scripts
    for name in re.findall(r"-p\s+(brulion-[a-z0-9-]+)\s+--test", (ROOT / script).read_text(encoding="utf-8"))
})
expect(f"integration-sync.yml's scripts run the live tests of {tested}", {"brulion-caldav", "brulion-sync"} <= set(tested))
sync_crates = rust_closure(["brulion-cli", *tested, "brulion-app-io"], [*tested, "brulion-app-io"])
for name in ("brulion-cli", "brulion-drawing", "brulion-canvas", "brulion-vault", "brulion-app-io", "brulion-caldav", "brulion-sync"):
    expect(f"integration-sync.yml: {name} is among the {len(sync_crates)} crates it builds", name in sync_crates)
sync_direct = [
    "rust/crates/brulion-caldav/src/lib.rs",
    "rust/crates/brulion-sync/src/lib.rs",
    "rust/crates/brulion-publish/src/lib.rs",
    "rust/crates/brulion-app-io/src/lib.rs",
    "rust/crates/brulion-crypto/src/lib.rs",
    "rust/crates/brulion-encryption/src/lib.rs",
    "rust/crates/brulion-drawing/src/lib.rs",
    "rust/crates/brulion-canvas/src/lib.rs",
    "rust/crates/brulion-cli/src/main.rs",
    *sync_scripts,
    ".github/workflows/integration-sync.yml",
]
check(
    "integration-sync.yml",
    ["push"],
    crate_paths(sync_crates) + shared + sync_scripts + [".github/workflows/integration-sync.yml"],
)
check("integration-sync.yml", ["pull_request"], sync_direct)
sync_doc = load("integration-sync.yml")
expect(
    "integration-sync.yml pull_request skips unrelated transitive crate changes (push to main runs full closure)",
    not trigger_matches(sync_doc["on"].get("pull_request", False), "rust/crates/brulion-spell/src/lib.rs"),
)

print()
print(f"tst_workflow_paths: {'FAILED, ' + str(failed) + ' failure(s)' if failed else 'all passed'}")
sys.exit(1 if failed else 0)
