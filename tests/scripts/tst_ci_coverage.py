#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Tests that every test suite of the repository runs in some GitHub Actions workflow.

A suite nobody runs guards nothing: tests/web/publish.e2e.mjs, tests/android/unit/*.test.mjs,
tst_markdown_page.sh and tst_store_manifests.sh once sat in the tree for months while no workflow
started them. Checked here:

  * every suite — tests/**/*.test.mjs, tests/**/*.e2e.mjs and tests/scripts/tst_* — is run by a
    `run:` step of a workflow in .github/workflows/: named as the program, or as the script of an
    interpreter (bash, sh, python3, node, `node --test`), or matched by a glob given to one (as the
    shell expands it: `*` stays within a folder), or run by a runner this test knows:
      - scripts/web-test.sh (no flag: wasm-app.config.mjs, --clipper: clipper.config.mjs,
        --publish: publish.config.mjs) and `playwright test -c <config>`: the config's testMatch;
      - scripts/desktop-test.sh: `node --test` in tests/desktop (every *.test.mjs there);
    a mention in a comment, an `echo`, a path filter or a syntax check (`bash -n`, shellcheck)
    does not count;
  * the runners still do what this test assumes of them (web-test.sh passes those configs,
    desktop-test.sh runs `node --test` in tests/desktop);
  * the workflows that run the suites wired for this test (publish-e2e.yml, script-tests.yml) start
    on pushes to main, pull requests and by hand, on the paths of what they test, without a
    condition that would skip a pull request;
  * the matching logic itself, on its own cases (Polish file names included).

Needs PyYAML. Usage: tests/scripts/tst_ci_coverage.py [repository root]
"""

import pathlib
import posixpath
import re
import shlex
import sys

try:
    import yaml
except ImportError:
    print("tst_ci_coverage: PyYAML is missing (nix shell nixpkgs#python3Packages.pyyaml)", file=sys.stderr)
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


# --- globs --------------------------------------------------------------------------------------------
# One matcher for both GitHub's path filters and the shell's globs in commands: `*` matches anything
# but `/`, `**` anything (`a/**/b` also `a/b`), `?` zero or one of the preceding character on
# GitHub — for the shell globs here only `*` and `[...]` occur —, `[...]` one character of a class.


def glob_regex(pattern: str) -> "re.Pattern[str] | None":
    if not pattern:
        return None
    out = []
    i = 0
    while i < len(pattern):
        c = pattern[i]
        if pattern.startswith("**", i):
            i += 2
            if pattern.startswith("/", i) and out and out[-1].endswith("/"):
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
                out.append(re.escape(c))
            else:
                body = pattern[i + 1 : end]
                out.append("[" + re.sub(r"([\\\]^])", r"\\\1", body) + "]" if body else re.escape("[]"))
                i = end
        else:
            out.append(re.escape(c))
        i += 1
    return re.compile("".join(out), re.DOTALL)


def paths_match(patterns: "list[str] | None", path: str) -> bool:
    """Whether a change to `path` passes a GitHub `paths` filter (None: no filter)."""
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
    if trigger is None:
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


# --- commands -----------------------------------------------------------------------------------------
INTERPRETERS = {"bash", "sh", "python3", "python", "node"}
# Words that start a command without being it.
PREFIXES = {"exec", "time", "then", "do", "else", "elif", "if", "while", "until", "!", "{", "(", "command"}
# Options of the interpreters that take a value as the next word.
VALUE_OPTIONS = {"--test-reporter", "--test-reporter-destination", "--test-name-pattern", "--import", "--require", "-r"}
WEB_TEST_CONFIGS = {"--clipper": "clipper.config.mjs", "--publish": "publish.config.mjs"}
WEB_TEST_DEFAULT = "wasm-app.config.mjs"
DESKTOP_SUITES = "tests/desktop/**/*.test.mjs"


def logical_lines(script: str) -> "list[str]":
    """The lines of a shell script with backslash continuations joined."""
    return script.replace("\\\r\n", " ").replace("\\\n", " ").splitlines()


def simple_commands(line: str) -> "list[list[str]]":
    """The words of each simple command of one line (split at ; & | && || and parentheses),
    comments dropped. A line shlex cannot read (a stray quote of a heredoc) splits on spaces."""
    lexer = shlex.shlex(line, posix=True, punctuation_chars=True)
    lexer.whitespace_split = True
    try:
        words = list(lexer)
    except ValueError:
        words = line.split()
    commands, current = [], []
    for word in words:
        if word and all(ch in "();<>|&" for ch in word):
            if word in (">", ">>", "<", "2>", "&>"):
                current.append(word)
                continue
            if current:
                commands.append(current)
            current = []
        else:
            current.append(word)
    if current:
        commands.append(current)
    return commands


def strip_redirects(words: "list[str]") -> "list[str]":
    out, skip = [], False
    for word in words:
        if skip:
            skip = False
            continue
        if word in (">", ">>", "<", "&>"):
            skip = True
            continue
        out.append(word)
    return out


def run_targets(words: "list[str]") -> "tuple[list[str], list[str]]":
    """(scripts or globs the command runs, its remaining words) — empty when it runs none."""
    words = strip_redirects(words)
    while words and (words[0] in PREFIXES or re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*=.*", words[0])):
        words = words[1:]
    if not words:
        return [], []
    prog, args = words[0], words[1:]
    if posixpath.basename(prog) not in INTERPRETERS:
        return [prog], args
    name = posixpath.basename(prog)
    if name in ("bash", "sh") and any(a in ("-n", "-c") or re.fullmatch(r"-[a-z]*n[a-z]*", a) for a in args):
        return [], []  # a syntax check, or a command string
    if name == "node" and any(a in ("--check", "-c", "-e", "--eval", "-p", "--print") for a in args):
        return [], []
    if name.startswith("python") and any(a in ("-c", "-m") for a in args):
        return [], []
    targets, skip = [], False
    for arg in args:
        if skip:
            skip = False
            continue
        if arg in VALUE_OPTIONS:
            skip = True
            continue
        if arg.startswith("-"):
            continue
        targets.append(arg)
        if name != "node":
            break  # bash/python: the first non-option word is the script, the rest its arguments
    return targets, []


def resolve(word: str, workdir: str) -> "str | None":
    """A word of a command as a path from the repository root; None for one built at run time."""
    if not word or "$" in word or "`" in word:
        return None
    return posixpath.normpath(posixpath.join(workdir, word))


def config_suites(config: str) -> "list[str]":
    """The test files a Playwright config (a path from the root) selects: its testMatch in testDir."""
    path = ROOT / config
    if not path.is_file():
        return []
    text = path.read_text(encoding="utf-8")
    match = re.search(r"testMatch:\s*['\"]([^'\"]+)['\"]", text)
    test_dir = re.search(r"testDir:\s*['\"]([^'\"]+)['\"]", text)
    if not match:
        return []
    base = posixpath.normpath(posixpath.join(posixpath.dirname(config), test_dir.group(1) if test_dir else "."))
    return [posixpath.normpath(posixpath.join(base, match.group(1)))]


def covered_patterns(script: str, workdir: str) -> "list[str]":
    """Paths and globs (from the repository root) of what a `run:` script runs."""
    found = []
    for line in logical_lines(script):
        for words in simple_commands(line):
            targets, rest = run_targets(words)
            for target in targets:
                path = resolve(target, workdir)
                if path is None:
                    continue
                found.append(path)
                if path == "scripts/web-test.sh":
                    flag = next((f for f in WEB_TEST_CONFIGS if f in rest), None)
                    found.extend(config_suites("tests/web/" + (WEB_TEST_CONFIGS[flag] if flag else WEB_TEST_DEFAULT)))
                elif path == "scripts/desktop-test.sh":
                    found.append(DESKTOP_SUITES)
            # `npx [--prefix DIR] playwright test -c CONFIG`
            if "playwright" in words and "test" in words:
                prefix_dir = workdir
                for i, word in enumerate(words[:-1]):
                    if word == "--prefix":
                        prefix_dir = resolve(words[i + 1], workdir) or workdir
                for i, word in enumerate(words):
                    config = None
                    if word in ("-c", "--config") and i + 1 < len(words):
                        config = words[i + 1]
                    elif word.startswith("--config="):
                        config = word.split("=", 1)[1]
                    if config:
                        base = workdir if prefix_dir == workdir else prefix_dir
                        path = resolve(config, base)
                        if path:
                            found.extend(config_suites(path))
    return found


def suite_covered(suite: str, patterns: "list[str]") -> bool:
    for pattern in patterns:
        if any(ch in pattern for ch in "*?["):
            rx = glob_regex(pattern)
            if rx is not None and rx.fullmatch(suite):
                return True
        elif pattern == suite:
            return True
    return False


# --- the logic on its own -----------------------------------------------------------------------------
def cov(script: str, workdir: str = ".") -> "list[str]":
    return covered_patterns(script, workdir)


for script, workdir, suite, want in [
    ("bash tests/scripts/tst_a.sh", ".", "tests/scripts/tst_a.sh", True),
    ("bash -n tests/scripts/tst_a.sh", ".", "tests/scripts/tst_a.sh", False),
    ("shellcheck -S warning tests/scripts/tst_a.sh", ".", "tests/scripts/tst_a.sh", False),
    ("echo tests/scripts/tst_a.sh", ".", "tests/scripts/tst_a.sh", False),
    ("# bash tests/scripts/tst_a.sh", ".", "tests/scripts/tst_a.sh", False),
    ("tests/scripts/tst_a.sh", ".", "tests/scripts/tst_a.sh", True),
    ("FOO=1 BAR=2 tests/scripts/tst_a.sh --flag", ".", "tests/scripts/tst_a.sh", True),
    ("python3 -I tests/scripts/tst_b.py", ".", "tests/scripts/tst_b.py", True),
    ("python3 -c 'import tests/scripts/tst_b.py'", ".", "tests/scripts/tst_b.py", False),
    ("python3 ../tests/scripts/tst_b.py ..", "rust", "tests/scripts/tst_b.py", True),
    ("bash tests/scripts/tst_store.sh tests/scripts/tst_other.sh", ".", "tests/scripts/tst_other.sh", False),
    ("set -e && bash tests/scripts/tst_a.sh; true", ".", "tests/scripts/tst_a.sh", True),
    ("if true; then bash tests/scripts/tst_a.sh; fi", ".", "tests/scripts/tst_a.sh", True),
    ("bash tests/scripts/tst_a.sh > out.txt 2>&1", ".", "tests/scripts/tst_a.sh", True),
    ("bash $dir/tst_a.sh", ".", "tests/scripts/tst_a.sh", False),
    ("node --test tests/android/unit/*.test.mjs", ".", "tests/android/unit/summary.test.mjs", True),
    ("node --test 'tests/android/*.test.mjs'", ".", "tests/android/unit/summary.test.mjs", False),
    ("node --test 'tests/android/*.test.mjs'", ".", "tests/android/brulion.e2e.test.mjs", True),
    ("X=$apk node --test --test-concurrency=1 \\\n  --test-reporter=spec --test-reporter-destination=stdout \\\n  'tests/android/*.test.mjs'",
     ".", "tests/android/brulion.e2e.test.mjs", True),
    ("node --test --test-reporter spec tests/x/a.test.mjs", ".", "tests/x/a.test.mjs", True),
    ("node --check tests/x/a.test.mjs", ".", "tests/x/a.test.mjs", False),
    ("node --test tests/pl/*.test.mjs", ".", "tests/pl/żółw-ąćęłńóśźż.test.mjs", True),
    ("node --test tests/pl/ż*.test.mjs", ".", "tests/pl/żółw.test.mjs", True),
    ("node --test tests/pl/ż*.test.mjs", ".", "tests/pl/zolw.test.mjs", False),
    ("bash tests/scripts/tst_zażółć.sh", ".", "tests/scripts/tst_zażółć.sh", True),
    ("bash tests/scripts/tst_zażółć.sh", ".", "tests/scripts/tst_zazolc.sh", False),
    ("scripts/web-test.sh --publish --cli x", ".", "tests/web/publish.e2e.mjs", True),
    ("scripts/web-test.sh --publish --cli x", ".", "tests/web/wasm-app.e2e.mjs", False),
    ("LANG=C scripts/web-test.sh --clipper", ".", "tests/web/clipper.e2e.mjs", True),
    ("scripts/web-test.sh --dist d", ".", "tests/web/wasm-app.e2e.mjs", True),
    ("echo scripts/web-test.sh --publish", ".", "tests/web/publish.e2e.mjs", False),
    ("npx playwright test -c wasm-app.config.mjs", "tests/web", "tests/web/wasm-app.e2e.mjs", True),
    ("npx playwright test -c wasm-app.config.mjs", "tests/web", "tests/web/wasm-app-scanner.e2e.mjs", True),
    ("npx playwright test --config=publish.config.mjs", "tests/web", "tests/web/publish.e2e.mjs", True),
    ("npx playwright test -c wasm-app.config.mjs", "tests/web", "tests/web/publish.e2e.mjs", False),
    ("npx playwright test -c wasm-app.config.mjs", "tests/web", "tests/web/clipper.e2e.mjs", False),
    ("scripts/desktop-test.sh --artifacts a", ".", "tests/desktop/undo.test.mjs", True),
    ("scripts/desktop-test.sh --artifacts a", ".", "tests/desktop/sub/x.test.mjs", True),
    ("scripts/desktop-test.sh", ".", "tests/android/brulion.e2e.test.mjs", False),
]:
    expect(
        f"logic: {script!r} in {workdir!r} {'runs' if want else 'does not run'} {suite}",
        suite_covered(suite, cov(script, workdir)) is want,
    )

expect("logic: a stray quote does not stop the scan", suite_covered("tests/scripts/tst_a.sh", cov("echo \"it's\nbash tests/scripts/tst_a.sh")))
expect("logic: a GitHub filter `tests/**` takes a Polish name", paths_match(["tests/**"], "tests/android/żółć.test.mjs"))
expect("logic: `!` negation in a filter wins when last", not paths_match(["tests/**", "!tests/web/**"], "tests/web/a.e2e.mjs"))
expect("logic: branches [main] keeps feature branches out", not branch_allowed({"branches": ["main"]}, "t3/x"))


# --- the runners still do what this test assumes ------------------------------------------------------
web_test = (ROOT / "scripts" / "web-test.sh").read_text(encoding="utf-8")
for config in [WEB_TEST_DEFAULT, *WEB_TEST_CONFIGS.values()]:
    expect(f"scripts/web-test.sh passes -c {config} to Playwright", f"-c {config}" in web_test)
    expect(
        f"tests/web/{config} selects a test file that exists",
        any(
            m.is_file()
            for p in config_suites(f"tests/web/{config}")
            for m in (ROOT.glob(p) if any(ch in p for ch in "*?[") else [ROOT / p])
        ),
    )
desktop_test = (ROOT / "scripts" / "desktop-test.sh").read_text(encoding="utf-8")
expect("scripts/desktop-test.sh runs `node --test` in tests/desktop", "node --test" in desktop_test and 'cd "$root/tests/desktop"' in desktop_test)


# --- every suite runs somewhere -----------------------------------------------------------------------
def load(path: pathlib.Path) -> dict:
    doc = yaml.safe_load(path.read_text(encoding="utf-8"))
    if not isinstance(doc, dict):
        return {}
    doc["on"] = doc.pop(True) if True in doc else doc.get("on", {})
    return doc


def iter_steps(steps: "list[object] | None", inherited_if: bool = False) -> "list[tuple[dict, bool]]":
    """Flattens regular steps and GitHub Actions native `parallel:` step blocks."""
    out = []
    for step in steps or []:
        if not isinstance(step, dict):
            continue
        has_if = inherited_if or ("if" in step)
        if isinstance(step.get("parallel"), list):
            out.extend(iter_steps(step["parallel"], has_if))
        else:
            out.append((step, has_if))
    return out


def step_scripts(doc: dict) -> "list[tuple[str, str, str]]":
    """(job id, working directory, script) of every `run:` step (including inside `parallel:`)."""
    out = []
    for job_id, job in (doc.get("jobs") or {}).items():
        if not isinstance(job, dict):
            continue
        job_dir = (((job.get("defaults") or {}).get("run") or {}).get("working-directory")) or "."
        for step, _has_if in iter_steps(job.get("steps")):
            if isinstance(step.get("run"), str):
                out.append((job_id, str(step.get("working-directory") or job_dir), step["run"]))
    return out


expect(
    "logic: step_scripts descends into native `parallel:` step blocks",
    step_scripts({"jobs": {"j": {"steps": [{"parallel": [{"run": "bash tests/scripts/tst_a.sh"}]}]}}})
    == [("j", ".", "bash tests/scripts/tst_a.sh")],
)


workflows = {p.name: load(p) for p in sorted(WORKFLOWS.glob("*.y*ml"))}
expect(f"found the workflows ({len(workflows)})", len(workflows) > 5)
runs_by_workflow = {
    name: [pat for _job, wd, script in step_scripts(doc) for pat in covered_patterns(script, wd)]
    for name, doc in workflows.items()
}

suites = sorted(
    {
        p.relative_to(ROOT).as_posix()
        for pattern in ("tests/**/*.test.mjs", "tests/**/*.e2e.mjs", "tests/scripts/tst_*")
        for p in ROOT.glob(pattern)
        if p.is_file() and "node_modules" not in p.parts
    }
)
expect(f"found the suites ({len(suites)})", len(suites) > 20)
uncovered = []
for suite in suites:
    where = [name for name, pats in runs_by_workflow.items() if suite_covered(suite, pats)]
    if not where:
        uncovered.append(suite)
    expect(f"{suite} runs in {', '.join(where) if where else 'NO workflow'}", where)


# --- the workflows wired for this test ---------------------------------------------------------------
def check_triggers(name: str, wanted: "list[str]") -> "dict | None":
    doc = workflows.get(name)
    expect(f"{name} exists", doc is not None)
    if doc is None:
        return None
    on = doc["on"] if isinstance(doc["on"], dict) else {}
    expect(f"{name}: can be started by hand (workflow_dispatch)", "workflow_dispatch" in on)
    for event in ("push", "pull_request"):
        expect(f"{name}: has a {event} trigger", event in on)
        trigger = on.get(event, False)
        missed = [p for p in wanted if not trigger_matches(trigger, p)]
        expect(f"{name}: {event} starts on all {len(wanted)} paths" + (f" — misses {missed}" if missed else ""), not missed)
    expect(f"{name}: push runs on main", branch_allowed(on.get("push", False), "main"))
    return doc


def check_runs_unconditionally(name: str, doc: "dict | None", suite: str) -> None:
    if doc is None:
        return
    jobs = doc.get("jobs") or {}
    hits = [job_id for job_id, wd, script in step_scripts(doc) if suite_covered(suite, covered_patterns(script, wd))]
    expect(f"{name}: a job runs {suite}", hits)
    for job_id in hits:
        job = jobs[job_id]
        job_dir = (((job.get("defaults") or {}).get("run") or {}).get("working-directory")) or "."
        steps = [
            (s, has_if)
            for s, has_if in iter_steps(job.get("steps"))
            if isinstance(s.get("run"), str)
            and suite_covered(suite, covered_patterns(s["run"], str(s.get("working-directory") or job_dir)))
        ]
        conditional = "if" in job or any(has_if for _s, has_if in steps)
        expect(f"{name}: job {job_id} runs {suite} without a condition that could skip a pull request", not conditional)


publish = check_triggers(
    "publish-e2e.yml",
    [
        "rust/crates/brulion-publish/src/lib.rs",
        "rust/crates/brulion-publish/Cargo.toml",
        "rust/crates/brulion-crypto/src/lib.rs",
        "rust/crates/brulion-cli/src/main.rs",
        "rust/Cargo.toml",
        "rust/Cargo.lock",
        "rust/rust-toolchain.toml",
        "scripts/rust-setup.sh",
        "scripts/web-test.sh",
        "tests/web/publish.e2e.mjs",
        "tests/web/publish.config.mjs",
        "tests/web/lib/servers.mjs",
        "tests/web/package.json",
        "tests/web/package-lock.json",
        ".github/workflows/publish-e2e.yml",
    ],
)
check_runs_unconditionally("publish-e2e.yml", publish, "tests/web/publish.e2e.mjs")
if publish is not None:
    text = (WORKFLOWS / "publish-e2e.yml").read_text(encoding="utf-8")
    expect("publish-e2e.yml builds brulion-cli", re.search(r"cargo build\b.*-p brulion-cli\b", text) is not None)
    expect("publish-e2e.yml installs Playwright's Chromium and Firefox", re.search(r"playwright install\b.*\bchromium\b.*\bfirefox\b", text) is not None)

scripts = check_triggers(
    "script-tests.yml",
    [
        "scripts/markdown-page.py",
        "scripts/store-manifests.py",
        "docs/PRIVACY.md",
        "tests/scripts/tst_markdown_page.sh",
        "tests/scripts/tst_store_manifests.sh",
        "tests/scripts/tst_ci_coverage.py",
        "tests/scripts/tst_android_resources.py",
        "scripts/app-control.sh",
        "scripts/app-control-scenes.mjs",
        "scripts/app-control-scenes/core.json",
        "scripts/ci-build.sh",
        "tests/desktop/lib/png.mjs",
        "tests/desktop/lib/scenes.mjs",
        "tests/scripts/fixtures/ci-app/build.json",
        "tests/scripts/tst_app_control_scenes.mjs",
        "tests/scripts/tst_ci_build.sh",
        "nix/packages/ci-app-wrap.nix",
        "nix/packages/desktop-runtime-inputs.nix",
        ".agents/skills/app-control/SKILL.md",
        ".agents/skills/plugin-dev/SKILL.md",
        ".claude/skills/app-control",
        ".claude/skills/plugin-dev",
        "packaging/agent/brulion/SKILL.md",
        "packaging/agent/brulion-extensions/SKILL.md",
        "nix/packages/cli-rs.nix",
        "docs/SYNTAX.md",
        "docs/NOTEBOOK-SETTINGS.md",
        "docs/WINDOWS.md",
        "docs/WASM.md",
        "CLAUDE.md",
        "GEMINI.md",
        "rust/crates/brulion-cli/src/registry/defs.rs",
        "tests/scripts/tst_agent_skills.py",
        "DESIGN.md",
        "docs/REDESIGN.md",
        "web/src/styles/tokens.css",
        "web/src/styles/theme.ts",
        "web/src/styles/views-polish.css",
        "web/src/styles/views/AgentsView.css",
        "web/src/styles/tokenHygiene.test.ts",
        "web/src/styles/scaleRatchet.baseline.json",
        "web/src/shell/useViewport.ts",
        "web/src/shell/nativeFeel.ts",
        "web/src/components/Modal.tsx",
        "rust/crates/brulion-app-ui/src/palette.rs",
        "rust/crates/brulion-app-ui/tests/palette.rs",
        "rust/crates/brulion-app-terminal/tests/view.rs",
        "rust/crates/brulion-codefiles/src/highlight.rs",
        "tests/scripts/tst_design_tokens.py",
        "web/src/rpc/nativeBridge.ts",
        "web/src/rpc/nativeBridge/android.ts",
        "src-tauri/src/lib.rs",
        "src-tauri/plugins/brulion-android/src/command_names.rs",
        "src-tauri/capabilities/default.json",
        "tests/scripts/tst_ipc_parity.py",
        "src-tauri/plugins/brulion-android/android/src/main/res/values-pl/strings.xml",
        "src-tauri/plugins/brulion-android/android/src/main/java/io/github/januszbit/brulion/android/AppLanguage.kt",
        "tests/android/lib/index-cache.mjs",
        "tests/android/summary.mjs",
        "tests/android/unit/summary.test.mjs",
        # A new suite anywhere, or a workflow that stops running one, starts this test.
        "tests/web/nowy.e2e.mjs",
        "tests/desktop/żółw.test.mjs",
        "tests/scripts/tst_nowy.sh",
        ".github/workflows/web-e2e.yml",
        ".github/workflows/script-tests.yml",
    ],
)
for suite in (
    "tests/android/unit/index-cache.test.mjs",
    "tests/android/unit/summary.test.mjs",
    "tests/scripts/tst_markdown_page.sh",
    "tests/scripts/tst_store_manifests.sh",
    "tests/scripts/tst_ci_coverage.py",
    "tests/scripts/tst_android_resources.py",
    "tests/scripts/tst_agent_skills.py",
    "tests/scripts/tst_design_tokens.py",
    "tests/scripts/tst_ci_build.sh",
    "tests/scripts/tst_app_control_scenes.mjs",
    "tests/scripts/tst_ipc_parity.py",
):
    check_runs_unconditionally("script-tests.yml", scripts, suite)
if scripts is not None:
    text = (WORKFLOWS / "script-tests.yml").read_text(encoding="utf-8")
    expect(
        "script-tests.yml gives tst_store_manifests.sh the script it tests",
        "tests/scripts/tst_store_manifests.sh scripts/store-manifests.py" in text,
    )

check_triggers(
    "web.yml",
    [
        "web/src/styles/tokens.css",
        ".claude/rules/design.md",
        "tests/scripts/tst_design_tokens.py",
    ],
)

print()
if uncovered:
    print("Suites no workflow runs:")
    for suite in uncovered:
        print(f"  {suite}")
print(f"tst_ci_coverage: {'FAILED, ' + str(failed) + ' failure(s)' if failed else 'all passed'}")
sys.exit(1 if failed else 0)
