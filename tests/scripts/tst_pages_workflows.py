#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Tests how .github/workflows/ deploy to GitHub Pages (docs/RELEASE_TAURI.md, "GitHub Pages"),
what tauri-release.yml's preflight checks before a release is built, and how rust.yml /
tauri-desktop.yml guard the bundled Hunspell dictionaries.

The site has one owner: .github/workflows/fdroid.yml deploys the whole of it — the download page,
the F-Droid repository in repo/, the browser app in app/, privacy.html. A Pages deployment replaces
the whole site, so anything else that deploys would wipe repo/. Checked here:

  * tauri-release.yml calls fdroid.yml once the release is published — a stable release signed with
    the release key, with deploy_pages — and never lets wasm-pages.yml deploy;
  * only fdroid.yml and wasm-pages.yml deploy at all, one deployment at a time; every caller of
    wasm-pages.yml passes `deploy: false`, and its own deploy job refuses a site that holds the
    F-Droid repository;
  * fdroid.yml tests a change in a pull request before a push to main deploys it, and skips the
    "Release v…" commit (its release is not published yet);
  * tauri-release.yml's preflight, which every other job of a release waits for, checks in every
    run that the committed built-in WASM plugins are those of plugins/ (builtin/SOURCE_SHA256) —
    plugins.yml does not run for a tag — and for a pull request runs the tests of the release
    scripts (tst_release.sh, tst_sync_versions.py); a pull request that changes any of these, or
    the scripts they test, starts it — rust.yml and tauri-desktop.yml included, since this test
    checks them too.

Needs PyYAML. Usage: tests/scripts/tst_pages_workflows.py [repository root]
"""

import pathlib
import re
import sys

try:
    import yaml
except ImportError:
    print("tst_pages_workflows: PyYAML is missing (nix shell nixpkgs#python3Packages.pyyaml)", file=sys.stderr)
    sys.exit(2)

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2])
WORKFLOWS = ROOT / ".github" / "workflows"
FDROID = "./.github/workflows/fdroid.yml"
WASM = "./.github/workflows/wasm-pages.yml"

failed = 0


def expect(what: str, ok: object) -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        print(f"FAIL!  : {what}")
        failed += 1


def load(name: str) -> dict:
    doc = yaml.safe_load((WORKFLOWS / name).read_text(encoding="utf-8"))
    # YAML 1.1 reads the key `on` as the boolean true.
    doc["on"] = doc.pop(True) if True in doc else doc.get("on", {})
    return doc


def condition(job: dict) -> str:
    return " ".join(str(job.get("if", "")).split())


def steps_using(job: dict, action: str) -> list[int]:
    return [i for i, step in enumerate(job.get("steps", [])) if str(step.get("uses", "")).startswith(action + "@")]


def steps_running(job: dict, command: str) -> list[dict]:
    """The job's steps with `command` as a whole line of their script: not in a comment or an echo,
    and with nothing after it that would hide its failure (`|| true`)."""
    return [
        step
        for step in job.get("steps", [])
        if command in (line.strip() for line in str(step.get("run", "")).splitlines())
    ]


docs = {path.name: load(path.name) for path in sorted(WORKFLOWS.glob("*.yml"))}
release, fdroid, wasm = docs["tauri-release.yml"], docs["fdroid.yml"], docs["wasm-pages.yml"]

# --- tauri-release.yml -------------------------------------------------------------------------------
job = release["jobs"].get("fdroid", {})
expect("tauri-release.yml has a job that calls fdroid.yml", job.get("uses") == FDROID)
expect("... as the release's own run (release: true)", job.get("with", {}).get("release") is True)
expect(
    "... for the tag it published",
    job.get("with", {}).get("tag") == "${{ needs.preflight.outputs.tag }}",
)
expect("... with the repository's secrets (secrets: inherit)", job.get("secrets") == "inherit")
expect("... after the release is published", {"preflight", "android", "publish"} <= set(job.get("needs", [])))
expect(
    "... allowed to deploy to GitHub Pages",
    job.get("permissions") == {"contents": "read", "pages": "write", "id-token": "write"},
)
when = condition(job)
for part in (
    "github.event_name == 'workflow_dispatch'",
    "inputs.publish == true",
    "inputs.deploy_pages == true",
    "needs.publish.result == 'success'",
    "!contains(needs.preflight.outputs.tag, '-')",
    "needs.android.outputs.signing != 'throwaway'",
):
    expect(f"... only when {part}", part in when)
expect("... every condition at once (no ||)", when and "||" not in when)
expect(
    "tauri-release.yml never lets wasm-pages.yml deploy (deploy: false, not an input)",
    release["jobs"]["wasm"].get("with", {}).get("deploy") is False,
)
preflight = "\n".join(str(step.get("run", "")) for step in release["jobs"]["preflight"]["steps"])
expect("preflight validates fdroid.yml's YAML", '".github/workflows/fdroid.yml"' in preflight)
expect("preflight runs this test", "tests/scripts/tst_pages_workflows.py" in preflight)
paths = release["on"]["pull_request"]["paths"]
# This test also checks rust.yml and tauri-desktop.yml (the bundled Hunspell dictionaries below), so a
# pull request that changes either of them must run it too.
for path in (
    ".github/workflows/fdroid.yml",
    ".github/workflows/wasm-pages.yml",
    ".github/workflows/rust.yml",
    ".github/workflows/tauri-desktop.yml",
    "tests/scripts/tst_pages_workflows.py",
):
    expect(f"a pull request that changes {path} runs preflight", path in paths)
expect(
    "the deploy_pages input speaks of the whole site",
    "F-Droid" in release["on"]["workflow_dispatch"]["inputs"]["deploy_pages"]["description"],
)

# --- tauri-release.yml: what preflight checks ----------------------------------------------------------
# No other workflow runs the tests of the release scripts, and plugins.yml, which checks the
# built-in WASM plugins against plugins/, does not run for a tag: preflight is the one place.
# Each command is looked for as a whole line of a step's script (steps_running).
PLUGINS_MANIFEST = "rust/crates/brulion-wasm-plugins/builtin/SOURCE_SHA256"
FRESH_PLUGINS = f"sha256sum -c --quiet {PLUGINS_MANIFEST}"
SCRIPT_TESTS = ("python3 tests/scripts/tst_sync_versions.py", "bash tests/scripts/tst_release.sh")
job = release["jobs"]["preflight"]
expect(
    "preflight runs for a pull request and for the release's own run (workflow_dispatch)",
    condition(job) == "github.event_name != 'push'" and not job.get("continue-on-error"),
)
for job_id, other in release["jobs"].items():
    if job_id not in ("handoff", "preflight"):
        needs = other.get("needs", [])
        expect(f"{job_id} waits for preflight", "preflight" in ([needs] if isinstance(needs, str) else needs))
for command in (*SCRIPT_TESTS, FRESH_PLUGINS):
    found = steps_running(job, command)
    expect(f"preflight runs {command}", found)
    expect("... and its failure fails the job (no continue-on-error)", found and not any(step.get("continue-on-error") for step in found))
    if command == FRESH_PLUGINS:
        # The check of what a release ships: in every run, the one that builds the release too.
        expect("... in every run, the release's own too (no `if`)", any("if" not in step for step in found))
    else:
        # A test of the scripts that cut the release: of no use once the tag is there.
        expect(
            "... for a pull request",
            any(condition(step) in ("", "github.event_name == 'pull_request'") for step in found),
        )
for path in (
    ".github/release-notes.md",
    ".github/workflows/tauri-release.yml",
    "scripts/release.sh",
    "scripts/sync-versions.py",
    "scripts/build-wasm-plugins.sh",
    "tests/scripts/tst_release.sh",
    "tests/scripts/tst_sync_versions.py",
    PLUGINS_MANIFEST,
):
    expect(f"a pull request that changes {path} runs preflight", path in paths)

# --- who deploys ------------------------------------------------------------------------------------
deployers = {}
for name, doc in docs.items():
    for job_id, job in doc.get("jobs", {}).items():
        if steps_using(job, "actions/deploy-pages"):
            deployers[(name, job_id)] = job
expect(
    f"only fdroid.yml and wasm-pages.yml deploy to GitHub Pages ({sorted(deployers)})",
    sorted(deployers) == [("fdroid.yml", "deploy"), ("wasm-pages.yml", "deploy")],
)
for (name, job_id), job in sorted(deployers.items()):
    expect(
        f"{name}: one deployment at a time, a running one finishes",
        job.get("concurrency") == {"group": "pages", "cancel-in-progress": False},
    )
    expect(f"{name}: deploys to the github-pages environment", job.get("environment", {}).get("name") == "github-pages")
for name, doc in docs.items():
    for job_id, job in doc.get("jobs", {}).items():
        if job.get("uses") == WASM:
            expect(f"{name}: {job_id} calls wasm-pages.yml with deploy: false", job.get("with", {}).get("deploy") is False)
        if job.get("uses") == FDROID:
            expect(f"{name}: {job_id} is the release's call of fdroid.yml", (name, job_id) == ("tauri-release.yml", "fdroid"))

# --- wasm-pages.yml ---------------------------------------------------------------------------------
job = wasm["jobs"]["deploy"]
when = condition(job)
expect("wasm-pages.yml deploys only when asked, never for a pull request", "inputs.deploy == true" in when and "github.event_name != 'pull_request'" in when)
for trigger in ("workflow_call", "workflow_dispatch"):
    expect(f"wasm-pages.yml: {trigger} does not deploy by default", wasm["on"][trigger]["inputs"]["deploy"]["default"] is False)
    expect(
        f"wasm-pages.yml: {trigger}'s deploy input says what it replaces",
        "F-Droid" in wasm["on"][trigger]["inputs"]["deploy"]["description"],
    )
steps = job["steps"]
guards = [i for i, step in enumerate(steps) if "repo/entry.jar" in str(step.get("run", ""))]
expect("wasm-pages.yml: a step looks for the F-Droid repository of the live site (repo/entry.jar)", guards)
if guards:
    guard = str(steps[guards[0]]["run"])
    expect("... and fails the job when it is there", re.search(r"\b200\)", guard) and "exit 1" in guard)
    expect("... and when it cannot tell", re.search(r"\*\)[^;]*::error::", guard, re.S))
    expect("... letting only a 404 through", re.search(r"\b404\)", guard))
    expect("... pointing at fdroid.yml", "fdroid.yml" in guard)
    later = steps_using(job, "actions/upload-pages-artifact") + steps_using(job, "actions/deploy-pages")
    expect("... before anything is uploaded or deployed", later and guards[0] < min(later))
    expect(
        "... at the site's own address (actions/configure-pages)",
        "steps.pages.outputs.base_url" in str(steps[guards[0]].get("env", {}))
        and any(step.get("id") == "pages" for step in steps[: guards[0]]),
    )

# --- fdroid.yml --------------------------------------------------------------------------------------
on = fdroid["on"]
expect("fdroid.yml: a push to main, by hand, from the release, a pull request", {"push", "workflow_dispatch", "workflow_call", "pull_request"} <= set(on))
expect("fdroid.yml: the release's call has `release` and `tag`", {"release", "tag"} <= set(on["workflow_call"].get("inputs", {})))
push_paths, pr_paths = set(on["push"]["paths"]), set(on.get("pull_request", {}).get("paths", []))
expect("fdroid.yml: whatever a push deploys from, a pull request tests first", push_paths and push_paths <= pr_paths)
for path in ("scripts/fdroid-repo.sh", "packaging/fdroid-repo/**", "tests/scripts/tst_fdroid_repo.sh", "tests/scripts/fdroid-fixture-apk.py"):
    expect(f"fdroid.yml: a pull request that changes {path} is tested", path in pr_paths)
jobs = fdroid["jobs"]
test = jobs.get("test", {})
runs = "\n".join(str(step.get("run", "")) for step in test.get("steps", []))
expect("fdroid.yml: the test job runs for pull requests only", "github.event_name == 'pull_request'" in condition(test))
expect("fdroid.yml: it checks the script's syntax", "bash -n scripts/fdroid-repo.sh" in runs)
expect("fdroid.yml: it runs tests/scripts/tst_fdroid_repo.sh", "tests/scripts/tst_fdroid_repo.sh" in runs)
expect(
    "fdroid.yml: ... with the real fdroid update (BRULION_FDROID_REAL)",
    any("BRULION_FDROID_REAL" in step.get("env", {}) for step in test.get("steps", [])),
)
expect("fdroid.yml: the test job has no secret", "secrets." not in str(test))
build = condition(jobs["build"])
expect("fdroid.yml: nothing is built for deployment in a pull request", "github.event_name != 'pull_request'" in build)
expect(
    "fdroid.yml: a pushed \"Release v…\" commit is skipped, the release's call is not",
    "inputs.release" in build and "!startsWith(github.event.head_commit.message, 'Release v')" in build,
)
expect("fdroid.yml: deploy needs build", "build" in str(jobs["deploy"].get("needs", "")))
expect("fdroid.yml: no deployment in a pull request", "github.event_name != 'pull_request'" in condition(jobs["deploy"]))
text = (WORKFLOWS / "fdroid.yml").read_text(encoding="utf-8")
expect("fdroid.yml no longer speaks of the removed release.yml", not re.search(r"(?<!tauri-)release\.yml", text))
expect("fdroid.yml names its caller, tauri-release.yml", "tauri-release.yml" in text)
build_runs = "\n".join(str(step.get("run", "")) for step in jobs["build"]["steps"])
for path in ("index.html", "privacy.html", "repo/index-v2.json", "repo/entry.jar", "app/index.html", "app/wasm/brulion_wasm_bg.wasm"):
    expect(f"fdroid.yml: the site is checked for {path} before it is uploaded", f"dist-fdroid/{path}" in build_runs)

# --- bundled Hunspell dictionaries (rust.yml & tauri-desktop.yml) ------------------------------------
rust_wf, desktop_wf = docs["rust.yml"], docs["tauri-desktop.yml"]
rust_push_paths = rust_wf["on"]["push"]["paths"]
expect(
    "rust.yml: push paths include src-tauri/resources/dictionaries/** for brulion-spell's shipped-dictionary test",
    "src-tauri/resources/dictionaries/**" in rust_push_paths,
)

desktop_pr_paths = desktop_wf["on"].get("pull_request", {}).get("paths", [])
for path in (
    "src-tauri/tauri.conf.json",
    "src-tauri/resources/dictionaries/**",
    "scripts/check-desktop-dictionaries.py",
    "tests/scripts/tst_check_desktop_dictionaries.py",
    ".github/workflows/tauri-desktop.yml",
):
    expect(f"tauri-desktop.yml: a pull request that changes {path} runs the desktop packaging checks", path in desktop_pr_paths)

plan_job = desktop_wf["jobs"]["plan"]
plan_unit_test_steps = steps_running(plan_job, "python3 tests/scripts/tst_check_desktop_dictionaries.py")
expect(
    "tauri-desktop.yml: plan runs python3 tests/scripts/tst_check_desktop_dictionaries.py",
    plan_unit_test_steps,
)
expect(
    "... and its failure fails the job (no continue-on-error)",
    plan_unit_test_steps and not any(step.get("continue-on-error") for step in plan_unit_test_steps),
)
expect(
    "... for a pull request",
    any(condition(step) in ("", "github.event_name == 'pull_request'") for step in plan_unit_test_steps),
)

pkg_job = desktop_wf["jobs"]["package"]
pkg_steps = pkg_job["steps"]
stage_indices = [i for i, step in enumerate(pkg_steps) if step.get("name") == "Stage desktop bundles"]
expect("tauri-desktop.yml: package has a 'Stage desktop bundles' step", stage_indices)
if stage_indices:
    stage_run = str(pkg_steps[stage_indices[0]].get("run", ""))
    expect(
        "tauri-desktop.yml: Windows portable .zip includes src-tauri/target/release/dictionaries beside brulion.exe",
        "src-tauri/target/release/dictionaries" in stage_run,
    )

dict_check_indices = [
    i
    for i, step in enumerate(pkg_steps)
    if "scripts/check-desktop-dictionaries.py" in str(step.get("run", ""))
    and "--dir dist-desktop" in str(step.get("run", ""))
    and "--source-dir src-tauri/resources/dictionaries" in str(step.get("run", ""))
]
expect(
    "tauri-desktop.yml: package runs scripts/check-desktop-dictionaries.py on dist-desktop against src-tauri/resources/dictionaries",
    dict_check_indices,
)
if dict_check_indices:
    idx = dict_check_indices[0]
    step = pkg_steps[idx]
    expect("... in every run and on every OS (no `if`)", "if" not in step)
    expect("... and its failure fails the job (no continue-on-error)", not step.get("continue-on-error"))
    expect("... after staging desktop bundles", stage_indices and idx > stage_indices[0])
    uploads = steps_using(pkg_job, "actions/upload-artifact")
    expect("... before uploading desktop artifacts", uploads and idx < min(uploads))

print()
if failed:
    print(f"Totals: {failed} failed")
    sys.exit(1)
print("Totals: all passed")
