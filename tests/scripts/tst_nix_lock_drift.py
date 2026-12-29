#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Tests that CI catches Nix package hash/lock drift before it lands on main.

nix/packages/tauri-npm-deps.nix pins a fixed-output hash of web/package-lock.json, and
nix/packages/cli-rs.nix / nix/packages/tauri.nix vendor rust/Cargo.lock and src-tauri/Cargo.lock.
A lockfile change that leaves the Nix packages behind merges green unless CI looks at it. Checked:

  * nix-rust.yml (the only job building .#brulion and .#brulion-cli) starts on push and on pull
    requests for rust/Cargo.lock, src-tauri/Cargo.lock, web/package-lock.json, nix/** and flake.lock;
  * a workflow that starts (push, pull request, workflow_dispatch) for web/package-lock.json,
    nix/packages/tauri-npm-deps.nix, scripts/update-nix-npm-hash.sh and flake.lock installs Nix and
    runs `scripts/update-nix-npm-hash.sh --check`, and runs this test too;
  * scripts/update-nix-npm-hash.sh itself, on a temporary copy of the repository files it reads,
    with a stand-in `nix` (jq normalization in Python, a sha256 of the normalized lockfile in place
    of prefetch-npm-deps): --check exits 1 with "is out of date" on a changed dependency or a
    changed pinned hash, exits 0 when only the root version fields changed, never writes the .nix
    file; an unknown flag exits 2, --help exits 0; without --check it rewrites the hash.

The real prefetch-npm-deps against the live repository is CI's own step
(`bash scripts/update-nix-npm-hash.sh --check` in nix-lock-drift.yml), not part of this test.

Needs PyYAML. Usage: tests/scripts/tst_nix_lock_drift.py [repository root]
"""

import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

try:
    import yaml
except ImportError:
    print("tst_nix_lock_drift: PyYAML is missing (nix shell nixpkgs#python3Packages.pyyaml)", file=sys.stderr)
    sys.exit(2)

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2])
WORKFLOWS = ROOT / ".github" / "workflows"
SCRIPT = "scripts/update-nix-npm-hash.sh"
NPM_DEPS = "nix/packages/tauri-npm-deps.nix"
LOCKFILE = "web/package-lock.json"

failed = 0


def expect(what: str, ok: object) -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        print(f"FAIL!  : {what}")
        failed += 1


def load(path: pathlib.Path) -> dict:
    doc = yaml.safe_load(path.read_text(encoding="utf-8")) or {}
    # YAML 1.1 reads the key `on` as the boolean true.
    doc["on"] = doc.pop(True) if True in doc else doc.get("on", {})
    return doc


def glob_re(pattern: str) -> re.Pattern:
    """A GitHub Actions path filter as a regular expression (`**`, `*`, `?`)."""
    out = ""
    i = 0
    while i < len(pattern):
        if pattern.startswith("**", i):
            out += ".*"
            i += 2
        elif pattern[i] == "*":
            out += "[^/]*"
            i += 1
        elif pattern[i] == "?":
            out += "[^/]"
            i += 1
        else:
            out += re.escape(pattern[i])
            i += 1
    return re.compile(out + r"\Z")


def triggers(doc: dict, event: str, path: str) -> bool:
    """Whether a change of `path` alone starts the workflow on `event`."""
    on = doc.get("on") or {}
    if isinstance(on, str):
        on = {on: None}
    elif isinstance(on, list):
        on = {name: None for name in on}
    if event not in on:
        return False
    spec = on[event] or {}
    if "paths-ignore" in spec and any(glob_re(p).match(path) for p in spec["paths-ignore"]):
        return False
    if "paths" not in spec:
        return True
    hit = False
    for pattern in spec["paths"]:
        if pattern.startswith("!"):
            if glob_re(pattern[1:]).match(path):
                hit = False
        elif glob_re(pattern).match(path):
            hit = True
    return hit


def steps(doc: dict):
    for job in (doc.get("jobs") or {}).values():
        yield job, job.get("steps") or []


def branch_allowed(doc: dict, event: str, branch: str) -> bool:
    on = doc.get("on") or {}
    if not isinstance(on, dict) or event not in on:
        return False
    spec = on[event] or {}
    if not isinstance(spec, dict):
        return True
    if "branches" in spec:
        return any(glob_re(p).match(branch) for p in spec["branches"])
    if "branches-ignore" in spec:
        return not any(glob_re(p).match(branch) for p in spec["branches-ignore"])
    return True


# --- Workflows -------------------------------------------------------------------------------

nix_rust = load(WORKFLOWS / "nix-rust.yml")
for event in ("push", "pull_request"):
    for path in ("rust/Cargo.lock", "src-tauri/Cargo.lock", LOCKFILE, "nix/packages/cli-rs.nix", "flake.lock"):
        expect(f"nix-rust.yml starts on {event} for {path}", triggers(nix_rust, event, path))
expect("nix-rust.yml push runs on main", branch_allowed(nix_rust, "push", "main"))
expect(
    "nix-rust.yml push does not double-trigger on feature branches (pull_request covers them)",
    not branch_allowed(nix_rust, "push", "t3/some-feature"),
)
nix_rust_jobs = nix_rust.get("jobs") or {}
expect(
    "nix-rust.yml gates nixos-vm on a plan job for PRs (skips 30m KVM VMs on pure lockfile bumps)",
    "plan" in nix_rust_jobs
    and "plan" in (nix_rust_jobs.get("nixos-vm", {}).get("needs") or [])
    and "needs.plan.outputs.run_vm == 'true'" in str(nix_rust_jobs.get("nixos-vm", {}).get("if", "")),
)

CHECK = re.compile(r"(^|[\s/])scripts/update-nix-npm-hash\.sh\s+--check\b", re.M)
SELF = "tests/scripts/tst_nix_lock_drift.py"
checkers = []
for wf in sorted(WORKFLOWS.glob("*.y*ml")):
    doc = load(wf)
    for job, job_steps in steps(doc):
        runs = [str(s.get("run", "")) for s in job_steps]
        idx = [i for i, r in enumerate(runs) if CHECK.search(r)]
        if not idx:
            continue
        nix_at = [i for i, s in enumerate(job_steps) if "nix-installer-action" in str(s.get("uses", ""))]
        checkers.append((wf.name, doc, job, runs, idx[0], nix_at))

expect("some workflow job runs `scripts/update-nix-npm-hash.sh --check`", checkers)
for name, doc, job, runs, at, nix_at in checkers:
    expect(f"{name}: Nix is installed before the hash check", nix_at and nix_at[0] < at)
    expect(f"{name}: the same job runs {SELF}", any(SELF in r for r in runs))
    expect(f"{name}: can be started by hand (workflow_dispatch)", "workflow_dispatch" in (doc["on"] or {}))
    expect(f"{name}: the hash check job is fast (timeout-minutes <= 30)", 0 < int(job.get("timeout-minutes", 360)) <= 30)
    expect(f"{name}: push runs on main", branch_allowed(doc, "push", "main"))
    expect(
        f"{name}: push does not double-trigger on feature branches (pull_request covers them)",
        not branch_allowed(doc, "push", "t3/some-feature"),
    )
    for event in ("push", "pull_request"):
        for path in (LOCKFILE, NPM_DEPS, SCRIPT, "flake.lock", SELF, f".github/workflows/{name}"):
            expect(f"{name} starts on {event} for {path}", triggers(doc, event, path))

# --- nix/packages/tauri.nix fileset covers docs included by src-tauri ------------------------

TAURI_NIX = (ROOT / "nix" / "packages" / "tauri.nix").read_text(encoding="utf-8")
INCLUDE_RE = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"\s*\)')
missing_docs = set()
for rs in sorted((ROOT / "src-tauri").rglob("*.rs")):
    if "target" in rs.parts:
        continue
    for match in INCLUDE_RE.finditer(rs.read_text(encoding="utf-8")):
        resolved = (rs.parent / match.group(1)).resolve()
        try:
            rel = resolved.relative_to(ROOT.resolve()).as_posix()
        except ValueError:
            continue
        if rel.startswith("docs/"):
            # Covered if ../../docs/<file> or a parent dir like ../../docs/guide is listed.
            parts = rel.split("/")
            prefixes = [f"../../{'/'.join(parts[:i])}" for i in range(1, len(parts) + 1)]
            if not any(re.search(rf"(?<![\w./-]){re.escape(p)}(?![\w./-])", TAURI_NIX) for p in prefixes):
                missing_docs.add(rel)
expect(
    f"nix/packages/tauri.nix fileset includes every docs/* embedded by src-tauri (missing: {sorted(missing_docs)})",
    not missing_docs,
)

# --- scripts/update-nix-npm-hash.sh ---------------------------------------------------------

FAKE_NIX = r'''#!/usr/bin/env python3
# Stand-in for `nix run --inputs-from . nixpkgs#<tool> -- ARGS...` used by update-nix-npm-hash.sh.
import base64, hashlib, json, os, sys
args = sys.argv[1:]
tool = next(a.split("#", 1)[1] for a in args if a.startswith("nixpkgs#"))
rest = args[args.index("--") + 1:]
with open(os.environ["FAKE_NIX_LOG"], "a") as log:
    log.write(tool + "\n")
if tool == "jq":
    expr, path = rest
    doc = json.load(open(path, encoding="utf-8"))
    # Only the filters the script may use: the normalization, or none (identity).
    if expr == '.version = "0.0.0" | .packages[""].version = "0.0.0"':
        doc["version"] = "0.0.0"
        doc.setdefault("packages", {}).setdefault("", {})["version"] = "0.0.0"
    elif expr != ".":
        sys.exit(f"fake nix: unexpected jq filter {expr}")
    json.dump(doc, sys.stdout, indent=2, ensure_ascii=False)
    print()
elif tool == "prefetch-npm-deps":
    assert os.environ.get("NPM_FETCHER_VERSION") == "1"
    (path,) = rest
    print("fetching dependencies...", file=sys.stderr)
    digest = hashlib.sha256(open(path, "rb").read()).digest()
    print("sha256-" + base64.b64encode(digest).decode())
else:
    sys.exit(f"fake nix: unexpected tool {tool}")
'''

LOCK = {
    "name": "brulion-web",
    "version": "0.45.0",
    "lockfileVersion": 3,
    "requires": True,
    "packages": {
        "": {"name": "brulion-web", "version": "0.45.0", "dependencies": {"react": "^19.0.0"}},
        "node_modules/react": {"version": "19.0.0", "resolved": "https://registry.npmjs.org/react/-/react-19.0.0.tgz"},
        "node_modules/zażółć": {"version": "1.0.0"},
    },
}


def write_lock(root: pathlib.Path, doc: dict) -> None:
    import json

    (root / LOCKFILE).write_text(json.dumps(doc, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def run(root: pathlib.Path, *args: str) -> subprocess.CompletedProcess:
    env = dict(os.environ, PATH=f"{root / 'fakebin'}{os.pathsep}{os.environ.get('PATH', '')}",
               FAKE_NIX_LOG=str(root / "nix.log"))
    return subprocess.run(["bash", str(root / SCRIPT), *args], capture_output=True, text=True, env=env, cwd=root)


def npm_deps_hash(root: pathlib.Path) -> str:
    m = re.search(r'^  hash = "([^"]*)";$', (root / NPM_DEPS).read_text(encoding="utf-8"), re.M)
    return m.group(1) if m else ""


with tempfile.TemporaryDirectory(prefix="tst_nix_lock_drift.") as tmp:
    root = pathlib.Path(tmp)
    for rel in (SCRIPT, NPM_DEPS):
        (root / rel).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / rel, root / rel)
    (root / "web").mkdir()
    (root / "fakebin").mkdir()
    fake = root / "fakebin" / "nix"
    fake.write_text(FAKE_NIX, encoding="utf-8")
    fake.chmod(0o755)

    r = run(root, "--help")
    expect("--help exits 0", r.returncode == 0)
    expect("--help prints the usage", "Usage: scripts/update-nix-npm-hash.sh [--check]" in r.stdout)

    r = run(root, "--bogus")
    expect("an unknown flag exits 2", r.returncode == 2)
    expect("an unknown flag is named on stderr", "unknown argument --bogus" in r.stderr)

    # Pin the hash of the base lockfile (the script without --check writes it).
    write_lock(root, LOCK)
    r = run(root)
    expect("without --check: exits 0 and updates the hash", r.returncode == 0 and "Updated " in r.stdout)
    base_hash = npm_deps_hash(root)
    expect("without --check: the pinned hash is a sha256 SRI hash", re.fullmatch(r"sha256-[A-Za-z0-9+/]+=*", base_hash))
    expect("the stand-in nix ran jq, then prefetch-npm-deps",
           (root / "nix.log").read_text().split() == ["jq", "prefetch-npm-deps"])

    r = run(root, "--check")
    expect("--check on an up-to-date file exits 0", r.returncode == 0 and "is up to date" in r.stdout)

    # A release version bump touches only the root version fields: the hash stays valid.
    bumped = {**LOCK, "version": "9.9.9", "packages": {**LOCK["packages"], "": {**LOCK["packages"][""], "version": "9.9.9"}}}
    write_lock(root, bumped)
    r = run(root, "--check")
    expect("--check after a root version bump only exits 0", r.returncode == 0)

    # A dependency change without regenerating tauri-npm-deps.nix.
    before = (root / NPM_DEPS).read_bytes()
    changed = {**LOCK, "packages": {**LOCK["packages"], "node_modules/react": {"version": "19.1.0"}}}
    write_lock(root, changed)
    r = run(root, "--check")
    expect("--check after a dependency change exits 1", r.returncode == 1)
    expect("--check after a dependency change says 'is out of date' on stderr", "is out of date" in r.stderr)
    expect("--check names the stale file", NPM_DEPS in r.stderr)
    expect("--check never writes the .nix file", (root / NPM_DEPS).read_bytes() == before)

    # A hand-edited pinned hash against an unchanged lockfile.
    write_lock(root, LOCK)
    text = (root / NPM_DEPS).read_text(encoding="utf-8").replace(base_hash, "sha256-" + "A" * 43 + "=")
    (root / NPM_DEPS).write_text(text, encoding="utf-8")
    r = run(root, "--check")
    expect("--check with a different pinned hash exits 1", r.returncode == 1 and "is out of date" in r.stderr)

    # A broken layout is an error (2), not drift (1).
    (root / NPM_DEPS).write_text("{ }\n", encoding="utf-8")
    r = run(root, "--check")
    expect("--check without a hash line exits 2", r.returncode == 2)

print(f"Totals: {'FAIL' if failed else 'PASS'} ({failed} failed)")
sys.exit(1 if failed else 0)
