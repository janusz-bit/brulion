#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Verifies that tests/scripts/extensions-api-manifest.json stays in 1:1 sync with the actual
Rust extension engine and that every documented gap is honestly reflected in docs/EXTENSIONS.md
and the three guide API references:

  * rust/crates/brulion-extensions/src/engine/api.rs     -> brulion.* registrations + ask/choose/form/ai/require
  * rust/crates/brulion-extensions/src/engine/env.rs     -> global print
  * rust/crates/brulion-extensions/src/engine/app.rs     -> brulion.app.* generic ops & own functions
  * rust/crates/brulion-extensions/src/prelude/ui.luau   -> brulion.ui.* builders
  * rust/crates/brulion-extensions/src/engine/mod.rs     -> Engine::hook_events()
  * rust/crates/brulion-extensions/src/appapi.rs         -> contribution_slots(), app_operations(), replaceable_views()

Also checks:
  * every "tested" entry references an existing desktop E2E test file containing its `match` text;
  * every "gap" entry has a non-empty `reason` and either an exact TODO.md heading (`P0:`–`P3:`)
    or `"untracked"`;
  * every "gap" entry's name appears in the app-status / known-gaps section of docs/EXTENSIONS.md
    and docs/guide/{en,pl,de}/ (English, Polish, German);
  * docs/EXTENSIONS.md contains no stale Qt/C++/QML source paths;
  * self-tests prove each drift check fails when broken.

Zero external dependencies (Python 3 stdlib only).
Usage: python3 tests/scripts/tst_extensions_manifest.py [repository root]
"""

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(
    sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]
).resolve()

VALID_STATUSES = {"tested", "gap"}

REF_FILES = [
    ("docs/EXTENSIONS.md", "## Current app status and known gaps"),
    ("docs/guide/en/Extension API.md", "## Current app status and known gaps"),
    ("docs/guide/pl/API rozszerzeń.md", "## Co działa w aplikacji i znane braki"),
    ("docs/guide/de/Erweiterungs-API.md", "## Was in der App funktioniert und bekannte Lücken"),
]

STALE_QT_PATTERNS = [
    r"\bsrc/core/",
    r"\bsrc/app/",
    r"\bsrc/cli/",
    r"\bqml/",
    r"\b3rdparty/",
    r"\btests/core/",
    r"\btests/app/",
    r"\bCMakeLists\.txt\b",
    r":/extensions/",
    r"\bbrulion-bridge\b",
    r"\bQVariant\b",
    r"\bTheme\.qml\b",
    r"\bLUA_USE_LONGJMP\b",
    r"\bBRULION_LUAU_CHECK\b",
    r"\btypecheck_none\.cpp\b",
    r"\bextensions/macros\.h\b",
    r"\bai/(?:ownmodels|gguf)\.h\b",
    r"\blocal::detectFormat\b",
    r"\b(?:tst_extensions_(?:host|assistant|types|docs|app|habits|flashcards|macros|shared|api|samples|events)|tst_ai_llama_formats)\b",
    r"\bwasm-smoke\b",
    r"\?selftest=",
]

GUIDE_FORBIDDEN_INTERNALS = [
    r"\.tsx\b",
    r"\btests/scripts/",
    r"\brun_hook\b",
    r"\bNoTypeChecker\b",
    r"\bTODO\.md\b",
    r"\bP[0-3]:",
    r"\bbrulion-app-shell\b",
    r"\bsrc-tauri\b",
    r"\bsrc-wasm\b",
]

failed = 0


def expect(what: str, ok: object, detail: str = "") -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        suffix = f" ({detail})" if detail else ""
        print(f"FAIL!  : {what}{suffix}")
        failed += 1


def extract_api_functions(api_rs: str, env_rs: str) -> set[str]:
    found: set[str] = set()
    m_tbl = re.search(r"let table: &\[\(&str, u8, ApiFn\)\] = &\[(.*?)\];", api_rs, re.S)
    if m_tbl:
        for name in re.findall(r'\("([^"]+)",\s*\d+,\s*[A-Za-z0-9_:]+\)', m_tbl.group(1)):
            found.add(f"brulion.{name}")
    m_q = re.search(r"for \(name, f\) in \[(.*?)\]", api_rs, re.S)
    if m_q:
        for name in re.findall(r'\("([^"]+)",', m_q.group(1)):
            found.add(f"brulion.{name}")
    if re.search(r'brulion\.raw_set\("ai",', api_rs):
        found.add("brulion.ai")
    if re.search(r'brulion\.raw_set\("require",', api_rs):
        found.add("brulion.require")
    if re.search(r'env\.raw_set\(\s*"print",', env_rs):
        found.add("print")
    return found


def extract_app_functions(app_rs: str) -> tuple[set[str], set[str]]:
    generic: set[str] = set()
    own: set[str] = set()
    m_gen = re.search(r"let generic: &\[\(&str, ApiFn\)\] = &\[(.*?)\];", app_rs, re.S)
    if m_gen:
        generic.update(re.findall(r'\("([^"]+)",\s*[A-Za-z0-9_:]+\)', m_gen.group(1)))
    m_own = re.search(r"let own: &\[\(&str, u8, ApiFn\)\] = &\[(.*?)\];", app_rs, re.S)
    if m_own:
        for name in re.findall(r'\("([^"]+)",\s*\d+,\s*[A-Za-z0-9_:]+\)', m_own.group(1)):
            own.add(f"brulion.app.{name}")
    return generic, own


def extract_ui_functions(ui_luau: str) -> set[str]:
    return {
        f"brulion.ui.{name}"
        for name in re.findall(r"^function ui\.([A-Za-z0-9_]+)\(", ui_luau, re.M)
    }


def extract_hook_events(mod_rs: str) -> set[str]:
    m = re.search(r"pub fn hook_events\(\) -> Vec<&'static str> \{\s*vec!\[(.*?)\]", mod_rs, re.S)
    if not m:
        return set()
    return set(re.findall(r'"([^"]+)"', m.group(1)))


def extract_appapi_slice(appapi_rs: str, fn_name: str) -> set[str]:
    m = re.search(
        rf"pub fn {re.escape(fn_name)}\(\) -> &'static \[&'static str\] \{{\s*&\[(.*?)\]",
        appapi_rs,
        re.S,
    )
    if not m:
        return set()
    return set(re.findall(r'"([^"]+)"', m.group(1)))


def extract_section(text: str, heading: str) -> str:
    idx = text.find(heading)
    if idx < 0:
        return ""
    rest = text[idx + len(heading) :]
    nxt = re.search(r"\n## ", rest)
    return rest[: nxt.start()] if nxt else rest


def find_stale_qt_refs(text: str) -> list[str]:
    hits: list[str] = []
    for lineno, line in enumerate(text.splitlines(), start=1):
        for pat in STALE_QT_PATTERNS:
            if re.search(pat, line):
                hits.append(f"line {lineno}: matched {pat!r}")
    return hits


def find_missing_doc_paths(text: str, root: pathlib.Path) -> list[str]:
    """Every backticked repository path (rust/, src-tauri/, src-wasm/, web/, plugins/, tests/,
    scripts/, docs/) without globs or brace expansions must exist on disk."""
    pattern = re.compile(
        r"`((?:rust|src-tauri|src-wasm|web|plugins|tests|scripts|docs)/[^`{}*\s:]+)(?::[0-9]+)?`"
    )
    missing: list[str] = []
    seen: set[str] = set()
    for m in pattern.finditer(text):
        rel = m.group(1).rstrip(".,;)")
        if rel in seen or rel.endswith("…") or "..." in rel:
            continue
        seen.add(rel)
        if not (root / rel).exists():
            missing.append(rel)
    return sorted(missing)


def find_guide_internals(section: str) -> list[str]:
    hits: list[str] = []
    for pat in GUIDE_FORBIDDEN_INTERNALS:
        m = re.search(pat, section)
        if m:
            hits.append(m.group(0))
    return hits


def check_manifest(
    manifest: dict,
    *,
    expected_functions: set[str],
    expected_app_ops: set[str],
    expected_events: set[str],
    expected_slots: set[str],
    expected_views: set[str],
    todo_text: str,
    ref_sections: dict[str, str],
    test_file_contents: dict[str, str],
) -> list[str]:
    errors: list[str] = []

    if manifest.get("schemaVersion") != 1:
        errors.append(f"schemaVersion must be 1, got {manifest.get('schemaVersion')!r}")

    def check_bucket(bucket: str, expected: set[str], require_doc_mention: bool = True) -> None:
        items = manifest.get(bucket)
        if not isinstance(items, list) or not items:
            errors.append(f"manifest.{bucket} must be a non-empty list")
            return
        seen: set[str] = set()
        for idx, item in enumerate(items):
            if not isinstance(item, dict):
                errors.append(f"{bucket}[{idx}] must be an object")
                continue
            name = item.get("name")
            if not isinstance(name, str) or not name.strip():
                errors.append(f"{bucket}[{idx}] missing non-empty name")
                continue
            if name in seen:
                errors.append(f"{bucket}: duplicate entry '{name}'")
            seen.add(name)

            status = item.get("status")
            if status not in VALID_STATUSES:
                errors.append(f"{bucket}.{name}: invalid status {status!r} (expected one of {sorted(VALID_STATUSES)})")
                continue

            if status == "tested":
                test_rel = item.get("test")
                match = item.get("match")
                if not isinstance(test_rel, str) or not test_rel.startswith("tests/desktop/"):
                    errors.append(f"{bucket}.{name}: tested entry must point to tests/desktop/*.test.mjs")
                elif test_rel not in test_file_contents:
                    errors.append(f"{bucket}.{name}: referenced test file '{test_rel}' does not exist")
                elif not isinstance(match, str) or not match or match not in test_file_contents[test_rel]:
                    errors.append(f"{bucket}.{name}: match={match!r} not found in '{test_rel}'")

                partial = item.get("partialGap")
                if partial is not None:
                    if not isinstance(partial, dict):
                        errors.append(f"{bucket}.{name}: partialGap must be an object")
                    else:
                        ptodo = partial.get("todo", "")
                        preason = partial.get("reason", "")
                        if not isinstance(preason, str) or not preason.strip():
                            errors.append(f"{bucket}.{name}: partialGap.reason must be non-empty")
                        if not isinstance(ptodo, str) or not ptodo.strip():
                            errors.append(f"{bucket}.{name}: partialGap.todo must be non-empty")
                        elif ptodo != "untracked" and ptodo not in todo_text:
                            errors.append(f"{bucket}.{name}: partialGap.todo not found in TODO.md: {ptodo!r}")
            else:
                todo = item.get("todo")
                reason = item.get("reason")
                if not isinstance(reason, str) or not reason.strip():
                    errors.append(f"{bucket}.{name}: gap entry missing non-empty reason")
                if not isinstance(todo, str) or not todo.strip():
                    errors.append(f"{bucket}.{name}: gap entry missing non-empty todo")
                elif todo != "untracked" and todo not in todo_text:
                    errors.append(f"{bucket}.{name}: gap todo not found in TODO.md: {todo!r}")

                if require_doc_mention:
                    token = name
                    pat = re.compile(rf"(?<![A-Za-z0-9_.]){re.escape(token)}(?![A-Za-z0-9_])")
                    for ref_path, section in ref_sections.items():
                        if not pat.search(section):
                            errors.append(
                                f"{bucket}.{name}: gap not named in status/gaps section of {ref_path}"
                            )

        missing = sorted(expected - seen)
        stale = sorted(seen - expected)
        if missing:
            errors.append(f"{bucket}: missing source items {missing}")
        if stale:
            errors.append(f"{bucket}: stale manifest items not in source {stale}")

    check_bucket("functions", expected_functions)
    check_bucket("appOperations", expected_app_ops)
    check_bucket("events", expected_events)
    check_bucket("slots", expected_slots)
    check_bucket("replaceableViews", expected_views)
    return errors


def run_self_tests() -> None:
    sample_api = """
    let table: &[(&str, u8, ApiFn)] = &[
        ("pages", 1, pages),
        ("settings", 1, super::settings::settings),
    ];
    for (name, f) in [("ask", ask as ApiFn)] {}
    brulion.raw_set("ai", x)?;
    brulion.raw_set("require", y)?;
    """
    sample_env = 'env.raw_set("print", x)?;'
    expect(
        "self-test: extracts brulion.* and print from api.rs/env.rs",
        extract_api_functions(sample_api, sample_env)
        == {"brulion.pages", "brulion.settings", "brulion.ask", "brulion.ai", "brulion.require", "print"},
    )
    sample_app = """
    let generic: &[(&str, ApiFn)] = &[("state", op_state)];
    let own: &[(&str, u8, ApiFn)] = &[("theme", 0, theme)];
    """
    expect(
        "self-test: extracts generic and own from app.rs",
        extract_app_functions(sample_app) == ({"state"}, {"brulion.app.theme"}),
    )
    expect(
        "self-test: extracts ui builders from ui.luau",
        extract_ui_functions("function ui.row(c) end\nfunction ui.button(a) end\n")
        == {"brulion.ui.row", "brulion.ui.button"},
    )

    good = {
        "schemaVersion": 1,
        "functions": [
            {"name": "brulion.pages", "status": "tested", "test": "tests/desktop/smoke.test.mjs", "match": "brulion.pages"},
            {"name": "brulion.on", "status": "gap", "todo": "P2: hooks", "reason": "no caller"},
        ],
        "appOperations": [{"name": "state", "status": "gap", "todo": "P2: app", "reason": "fake"}],
        "events": [{"name": "save", "status": "gap", "todo": "P2: hooks", "reason": "no caller"}],
        "slots": [{"name": "toolbar", "status": "gap", "todo": "P2: slots", "reason": "not rendered"}],
        "replaceableViews": [{"name": "journals", "status": "gap", "todo": "P2: rules", "reason": "singular journal"}],
    }
    common_kwargs = dict(
        expected_functions={"brulion.pages", "brulion.on"},
        expected_app_ops={"state"},
        expected_events={"save"},
        expected_slots={"toolbar"},
        expected_views={"journals"},
        todo_text="P2: hooks\nP2: app\nP2: slots\nP2: rules\n",
        ref_sections={
            "docs/EXTENSIONS.md": "brulion.on state save toolbar journals",
        },
        test_file_contents={
            "tests/desktop/smoke.test.mjs": "brulion.pages()",
        },
    )
    expect("self-test: valid manifest passes", check_manifest(good, **common_kwargs) == [])

    missing_errs = check_manifest(
        good,
        **{**common_kwargs, "expected_functions": {"brulion.pages", "brulion.on", "brulion.newFn"}},
    )
    expect(
        "self-test: fails when engine function is missing from manifest",
        any("missing source items ['brulion.newFn']" in e for e in missing_errs),
        str(missing_errs),
    )

    dropped_fn = json.loads(json.dumps(good))
    dropped_fn["functions"] = [f for f in dropped_fn["functions"] if f["name"] != "brulion.pages"]
    dropped_errs = check_manifest(dropped_fn, **common_kwargs)
    expect(
        "self-test: fails when an engine function is dropped from manifest",
        any("missing source items ['brulion.pages']" in e for e in dropped_errs),
        str(dropped_errs),
    )

    bad_test = json.loads(json.dumps(good))
    bad_test["functions"][0]["match"] = "nonexistent_call"
    bad_test_errs = check_manifest(bad_test, **common_kwargs)
    expect(
        "self-test: fails when tested match string is missing from test file",
        any("match='nonexistent_call' not found" in e for e in bad_test_errs),
        str(bad_test_errs),
    )

    missing_doc_errs = check_manifest(
        good,
        **{**common_kwargs, "ref_sections": {"docs/EXTENSIONS.md": "only brulion.on"}},
    )
    expect(
        "self-test: fails when a gap is missing from docs status section",
        any("toolbar: gap not named" in e for e in missing_doc_errs),
        str(missing_doc_errs),
    )

    bad_todo_errs = check_manifest(
        good,
        **{**common_kwargs, "todo_text": "P2: hooks\n"},
    )
    expect(
        "self-test: fails when a gap TODO item is not found in TODO.md",
        any("gap todo not found in TODO.md" in e for e in bad_todo_errs),
        str(bad_todo_errs),
    )

    expect(
        "self-test: catches stale Qt paths",
        bool(find_stale_qt_refs("see src/core/extensions/engine.h and qml/views/GymView.qml")),
    )
    expect(
        "self-test: accepts Rust crate paths",
        find_stale_qt_refs("see rust/crates/brulion-extensions/src/engine/api.rs") == [],
    )
    expect(
        "self-test: catches removed wasm-smoke.mjs and ?selftest= references",
        bool(find_stale_qt_refs("scripts/wasm-smoke.mjs --extensions ?selftest=extensions")),
    )
    expect(
        "self-test: catches missing backticked repository path",
        find_missing_doc_paths("see `scripts/does-not-exist.mjs`", ROOT)
        == ["scripts/does-not-exist.mjs"],
    )
    expect(
        "self-test: catches developer internals leaking into user guide",
        bool(find_guide_internals("see MobileKeyboardBar.tsx and TODO.md and run_hook")),
    )


def main() -> int:
    run_self_tests()

    manifest_path = ROOT / "tests/scripts/extensions-api-manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))

    api_rs = (ROOT / "rust/crates/brulion-extensions/src/engine/api.rs").read_text(encoding="utf-8")
    env_rs = (ROOT / "rust/crates/brulion-extensions/src/engine/env.rs").read_text(encoding="utf-8")
    app_rs = (ROOT / "rust/crates/brulion-extensions/src/engine/app.rs").read_text(encoding="utf-8")
    ui_luau = (ROOT / "rust/crates/brulion-extensions/src/prelude/ui.luau").read_text(encoding="utf-8")
    mod_rs = (ROOT / "rust/crates/brulion-extensions/src/engine/mod.rs").read_text(encoding="utf-8")
    appapi_rs = (ROOT / "rust/crates/brulion-extensions/src/appapi.rs").read_text(encoding="utf-8")
    todo_text = (ROOT / "TODO.md").read_text(encoding="utf-8")

    top_fns = extract_api_functions(api_rs, env_rs)
    app_generic, app_own = extract_app_functions(app_rs)
    ui_fns = extract_ui_functions(ui_luau)
    expected_functions = top_fns | app_own | ui_fns
    expected_app_ops = extract_appapi_slice(appapi_rs, "app_operations")
    expected_events = extract_hook_events(mod_rs)
    expected_slots = extract_appapi_slice(appapi_rs, "contribution_slots")
    expected_views = extract_appapi_slice(appapi_rs, "replaceable_views")

    expect(
        f"app.rs generic ops match appapi.rs app_operations ({len(expected_app_ops)} ops)",
        app_generic == expected_app_ops,
        f"app.rs={sorted(app_generic)} appapi.rs={sorted(expected_app_ops)}",
    )
    expect(f"parsed brulion/app/ui functions ({len(expected_functions)})", len(expected_functions) >= 90)
    expect(f"parsed hook events ({len(expected_events)})", len(expected_events) >= 8)
    expect(f"parsed UI slots ({len(expected_slots)})", len(expected_slots) >= 11)
    expect(f"parsed replaceable views ({len(expected_views)})", len(expected_views) >= 8)

    ref_sections: dict[str, str] = {}
    for rel, heading in REF_FILES:
        path = ROOT / rel
        if not path.is_file():
            expect(f"{rel} exists", False)
            ref_sections[rel] = ""
            continue
        text = path.read_text(encoding="utf-8")
        section = extract_section(text, heading)
        expect(f"{rel} has section {heading!r}", bool(section))
        ref_sections[rel] = section

    test_file_contents: dict[str, str] = {}
    for bucket in ("functions", "appOperations", "events", "slots", "replaceableViews"):
        for item in manifest.get(bucket, []):
            test_rel = item.get("test") if isinstance(item, dict) else None
            if isinstance(test_rel, str) and test_rel not in test_file_contents:
                test_path = ROOT / test_rel
                if test_path.is_file():
                    test_file_contents[test_rel] = test_path.read_text(encoding="utf-8")

    errors = check_manifest(
        manifest,
        expected_functions=expected_functions,
        expected_app_ops=expected_app_ops,
        expected_events=expected_events,
        expected_slots=expected_slots,
        expected_views=expected_views,
        todo_text=todo_text,
        ref_sections=ref_sections,
        test_file_contents=test_file_contents,
    )
    expect(
        "extensions-api-manifest.json matches Rust engine, desktop tests, TODO.md, and all 4 references",
        not errors,
        "; ".join(errors),
    )

    ext_md = (ROOT / "docs/EXTENSIONS.md").read_text(encoding="utf-8")
    stale_qt = find_stale_qt_refs(ext_md)
    expect(
        "docs/EXTENSIONS.md contains no stale Qt/C++/QML paths",
        not stale_qt,
        "; ".join(stale_qt[:10]),
    )

    sandbox_idx = ext_md.find("## Sandbox and limits")
    doc_paths_scope = ext_md[sandbox_idx:] if sandbox_idx >= 0 else ext_md
    missing_paths = find_missing_doc_paths(doc_paths_scope, ROOT)
    expect(
        "every backticked repo path in docs/EXTENSIONS.md (Sandbox, Layers, Tests) exists on disk",
        not missing_paths,
        ", ".join(missing_paths),
    )

    for rel, section in ref_sections.items():
        if rel.startswith("docs/guide/"):
            leaks = find_guide_internals(section)
            expect(
                f"{rel} status section contains no developer internals",
                not leaks,
                ", ".join(leaks),
            )

    if failed:
        print(f"\ntst_extensions_manifest: {failed} check(s) FAILED", file=sys.stderr)
        return 1
    print(
        f"\ntst_extensions_manifest: all checks passed "
        f"({len(expected_functions)} functions, {len(expected_app_ops)} app ops, "
        f"{len(expected_events)} events, {len(expected_slots)} slots, {len(expected_views)} replaceable views)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
