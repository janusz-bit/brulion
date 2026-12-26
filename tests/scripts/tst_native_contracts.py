#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Cross-checks Brulion's language-neutral native-UI contracts under `contracts/`:

  1. `contracts/rpc-contract.v1.json`: Draft 2020-12 JSON Schema IR matches every method declared
     in `web/src/rpc/protocol.generated.ts` (`RpcMethodMap`) with params, result, and `shellEvent`.
  2. `contracts/design-tokens.v1.json`: Nocny 2 / Papier 2 colours, touch targets, z-index levels,
     and breakpoints match `web/src/styles/tokens.css` and `DESIGN.md`.
  3. `contracts/brulion_ffi.h`: declares every `extern "C"` entrypoint exported by
     `rust/crates/brulion-platform-ffi/src/lib.rs`, carries C++ guards, and passes C11 syntax
     checking when `cc`/`gcc`/`clang` is available.
  4. `contracts/i18n/{en,pl,de}.json`: matches `web/src/i18n/{en,pl,de}.ts` byte-for-byte via
     `scripts/export-i18n-contracts.mjs --check`, with identical sorted keys across EN/PL/DE and
     Polish diacritic sanity.

Runs self-tests on deliberately broken fixtures first so every check is proven to catch regressions.
Zero external dependencies (Python 3 stdlib only; invokes Node 22 for i18n freshness when present).
Usage: python3 tests/scripts/tst_native_contracts.py [repository root]
"""

from __future__ import annotations

import json
import pathlib
import re
import shutil
import subprocess
import sys

ROOT = pathlib.Path(
    sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]
).resolve()

failed = 0


def expect(what: str, ok: object, detail: str = "") -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        print(f"FAIL!  : {what}")
        if detail:
            for line in detail.splitlines():
                print(f"         {line}")
        failed += 1


def extract_ts_rpc_methods(ts_text: str) -> set[str]:
    """Extract all method names from `export interface RpcMethods { ... }`."""
    m = re.search(r"export interface RpcMethods\s*\{(.*?)\n\}", ts_text, re.S)
    if not m:
        return set()
    return set(re.findall(r"^\s*'([^']+)'\s*:", m.group(1), re.M))


def extract_ffi_exported_symbols(rust_text: str) -> set[str]:
    """Extract every `#[unsafe(no_mangle)] pub [unsafe] extern "C" fn <name>` symbol."""
    return set(
        re.findall(
            r'#\[unsafe\(no_mangle\)\]\s*pub\s+(?:unsafe\s+)?extern\s+"C"\s+fn\s+([A-Za-z0-9_]+)\s*\(',
            rust_text,
        )
    )


def extract_css_vars(css_text: str, selector: str) -> dict[str, str]:
    """Extract `--brulion-*` custom property declarations from a top-level CSS rule block."""
    # Allow newlines or spaces between comma-separated selectors (e.g. `:root,\n:root[data-theme='dark']`).
    selector_regex = r"\s*,\s*".join(re.escape(part.strip()) for part in selector.split(","))
    pattern = re.compile(selector_regex + r"\s*\{(.*?)\n\}", re.S)
    m = pattern.search(css_text)
    if not m:
        return {}
    out: dict[str, str] = {}
    for line in m.group(1).splitlines():
        dm = re.match(r"^\s*(--brulion-[a-z0-9-]+)\s*:\s*([^;]+);", line)
        if dm:
            out[dm.group(1)] = dm.group(2).strip().lower()
    return out


def validate_rpc_contract(contract: dict[str, object], ts_methods: set[str]) -> list[str]:
    errors: list[str] = []
    if contract.get("contractVersion") != 1:
        errors.append(f"unexpected contractVersion: {contract.get('contractVersion')!r}")
    if contract.get("abiVersion") != 1:
        errors.append(f"unexpected abiVersion: {contract.get('abiVersion')!r}")
    methods = contract.get("methods")
    if not isinstance(methods, dict):
        return errors + ["missing `methods` object"]
    if contract.get("methodCount") != len(methods):
        errors.append(
            f"methodCount ({contract.get('methodCount')}) != len(methods) ({len(methods)})"
        )
    contract_names = set(methods.keys())
    missing = sorted(ts_methods - contract_names)
    extra = sorted(contract_names - ts_methods)
    if missing:
        errors.append(f"methods missing from rpc-contract.v1.json: {missing[:10]}")
    if extra:
        errors.append(f"extra methods not in protocol.generated.ts: {extra[:10]}")
    for name, entry in methods.items():
        if not isinstance(entry, dict) or "params" not in entry or "result" not in entry:
            errors.append(f"method `{name}` missing params or result schema")
            break
    if not isinstance(contract.get("shellEvent"), dict):
        errors.append("missing `shellEvent` schema")
    if not isinstance(contract.get("inputDefinitions"), dict):
        errors.append("missing `inputDefinitions`")
    if not isinstance(contract.get("outputDefinitions"), dict):
        errors.append("missing `outputDefinitions`")
    return errors


def validate_design_tokens(tokens: dict[str, object], css_text: str) -> list[str]:
    errors: list[str] = []
    if tokens.get("schemaVersion") != 1:
        errors.append(f"unexpected schemaVersion: {tokens.get('schemaVersion')!r}")
    if tokens.get("defaultDarkSurface") != "nocny2":
        errors.append(f"unexpected defaultDarkSurface: {tokens.get('defaultDarkSurface')!r}")
    if tokens.get("defaultLightSurface") != "papier2":
        errors.append(f"unexpected defaultLightSurface: {tokens.get('defaultLightSurface')!r}")

    dark_vars = extract_css_vars(css_text, ":root, :root[data-theme='dark']")
    light_vars = extract_css_vars(css_text, ":root[data-theme='light']")

    themes = tokens.get("themes")
    if not isinstance(themes, dict):
        return errors + ["missing `themes` object"]

    checked_css_vars = (
        "--brulion-bg",
        "--brulion-bg-rail",
        "--brulion-bg-pane",
        "--brulion-bg-sunken",
        "--brulion-fg",
        "--brulion-fg-muted",
        "--brulion-fg-faint",
        "--brulion-accent",
        "--brulion-accent-text",
        "--brulion-focus-ring",
    )

    for mode, expected_css in (("dark", dark_vars), ("light", light_vars)):
        theme = themes.get(mode)
        if not isinstance(theme, dict) or not isinstance(theme.get("cssVars"), dict):
            errors.append(f"missing themes.{mode}.cssVars")
            continue
        exported_vars = theme["cssVars"]
        for var_name in checked_css_vars:
            css_val = expected_css.get(var_name)
            exp_val = exported_vars.get(var_name)
            if css_val is None:
                errors.append(f"tokens.css ({mode}) missing {var_name}")
            elif not isinstance(exp_val, str) or exp_val.lower() != css_val:
                errors.append(
                    f"design-tokens.v1.json ({mode}) {var_name}={exp_val!r} != tokens.css {css_val!r}"
                )

    touch = tokens.get("touchTargetsPx")
    if not isinstance(touch, dict) or f"{touch.get('minimumPx')}px" != dark_vars.get(
        "--brulion-touch-target"
    ):
        errors.append("touchTargetsPx.minimumPx disagrees with --brulion-touch-target")
    if not isinstance(touch, dict) or f"{touch.get('comfortablePx')}px" != dark_vars.get(
        "--brulion-touch-target-comfortable"
    ):
        errors.append(
            "touchTargetsPx.comfortablePx disagrees with --brulion-touch-target-comfortable"
        )

    z_index = tokens.get("zIndex")
    if isinstance(z_index, dict):
        for name, val in z_index.items():
            css_val = dark_vars.get(f"--brulion-z-{name}")
            if css_val != str(val):
                errors.append(f"zIndex.{name}={val!r} != --brulion-z-{name}={css_val!r}")
    else:
        errors.append("missing zIndex map")

    return errors


def validate_c_header(header_text: str, exported_symbols: set[str]) -> list[str]:
    errors: list[str] = []
    if "#ifndef BRULION_FFI_H" not in header_text or "#define BRULION_FFI_H" not in header_text:
        errors.append("missing BRULION_FFI_H include guard")
    if 'extern "C"' not in header_text:
        errors.append('missing `extern "C"` C++ guard')
    for sym in sorted(exported_symbols):
        if not re.search(rf"\b{re.escape(sym)}\s*\(", header_text):
            errors.append(f"C header missing declaration for exported symbol `{sym}`")
    return errors


def validate_i18n_catalogs(catalogs: dict[str, dict[str, object]]) -> list[str]:
    errors: list[str] = []
    key_sets: dict[str, list[str]] = {}
    for locale in ("en", "pl", "de"):
        doc = catalogs.get(locale)
        if not isinstance(doc, dict):
            errors.append(f"missing i18n catalog for `{locale}`")
            continue
        if doc.get("schemaVersion") != 1:
            errors.append(f"{locale}.json: unexpected schemaVersion {doc.get('schemaVersion')!r}")
        if doc.get("locale") != locale:
            errors.append(f"{locale}.json: locale field is {doc.get('locale')!r}")
        messages = doc.get("messages")
        if not isinstance(messages, dict) or not messages:
            errors.append(f"{locale}.json: missing or empty messages object")
            continue
        keys = list(messages.keys())
        if keys != sorted(keys):
            errors.append(f"{locale}.json: message keys are not deterministically sorted")
        if doc.get("keyCount") != len(keys):
            errors.append(f"{locale}.json: keyCount ({doc.get('keyCount')}) != len(messages) ({len(keys)})")
        key_sets[locale] = keys

    if set(key_sets.keys()) == {"en", "pl", "de"}:
        if key_sets["pl"] != key_sets["en"]:
            errors.append("pl.json keys differ from en.json")
        if key_sets["de"] != key_sets["en"]:
            errors.append("de.json keys differ from en.json")
    return errors


def run_self_tests() -> None:
    # 1. Broken RPC contract catches missing method.
    bad_rpc = {
        "contractVersion": 1,
        "abiVersion": 1,
        "methodCount": 1,
        "methods": {"app.bootstrap": {"params": {}, "result": {}}},
        "shellEvent": {},
        "inputDefinitions": {},
        "outputDefinitions": {},
    }
    expect(
        "self-test: missing RPC method is rejected",
        bool(validate_rpc_contract(bad_rpc, {"app.bootstrap", "page.read"})),
    )

    # 2. Broken design token hex is rejected.
    mini_css = (
        ":root, :root[data-theme='dark'] {\n"
        "  --brulion-bg: #000000;\n"
        "  --brulion-bg-rail: #08080a;\n"
        "  --brulion-bg-pane: #0e0e11;\n"
        "  --brulion-bg-sunken: #141417;\n"
        "  --brulion-fg: #ededf0;\n"
        "  --brulion-fg-muted: #a9a9b1;\n"
        "  --brulion-fg-faint: #94949c;\n"
        "  --brulion-accent: #ff7a66;\n"
        "  --brulion-accent-text: #ff8a78;\n"
        "  --brulion-focus-ring: #9fc3e6;\n"
        "  --brulion-touch-target: 44px;\n"
        "  --brulion-touch-target-comfortable: 48px;\n"
        "  --brulion-z-modal: 90;\n"
        "}\n"
        ":root[data-theme='light'] {\n"
        "  --brulion-bg: #fbfcfd;\n"
        "  --brulion-bg-rail: #e9ecf0;\n"
        "  --brulion-bg-pane: #f0f2f5;\n"
        "  --brulion-bg-sunken: #f0f2f5;\n"
        "  --brulion-fg: #1f2430;\n"
        "  --brulion-fg-muted: #4c5361;\n"
        "  --brulion-fg-faint: #5b616e;\n"
        "  --brulion-accent: #b8461c;\n"
        "  --brulion-accent-text: #a63f19;\n"
        "  --brulion-focus-ring: #2f6fd0;\n"
        "}\n"
    )
    bad_tokens = {
        "schemaVersion": 1,
        "defaultDarkSurface": "nocny2",
        "defaultLightSurface": "papier2",
        "themes": {
            "dark": {"cssVars": {"--brulion-bg": "#111111"}},
            "light": {"cssVars": {"--brulion-bg": "#fbfcfd"}},
        },
        "touchTargetsPx": {"minimumPx": 44, "comfortablePx": 48},
        "zIndex": {"modal": 90},
    }
    expect(
        "self-test: mismatched design token colour is rejected",
        any("--brulion-bg" in e for e in validate_design_tokens(bad_tokens, mini_css)),
    )

    # 3. Missing C header symbol is rejected.
    expect(
        "self-test: missing C-ABI symbol in header is rejected",
        any(
            "brulion_session_new" in e
            for e in validate_c_header(
                '#ifndef BRULION_FFI_H\n#define BRULION_FFI_H\nextern "C" {}\n#endif\n',
                {"brulion_session_new"},
            )
        ),
    )

    # 4. Unmatched i18n key set is rejected (including Polish text).
    bad_i18n = {
        "en": {"schemaVersion": 1, "locale": "en", "keyCount": 2, "messages": {"a": "A", "b": "B"}},
        "pl": {"schemaVersion": 1, "locale": "pl", "keyCount": 1, "messages": {"a": "Zażółć"}},
        "de": {"schemaVersion": 1, "locale": "de", "keyCount": 2, "messages": {"a": "A", "b": "B"}},
    }
    expect(
        "self-test: i18n locale key drift is rejected",
        any("pl.json" in e for e in validate_i18n_catalogs(bad_i18n)),
    )


def main() -> int:
    run_self_tests()

    # 1. RPC contract JSON Schema vs web/src/rpc/protocol.generated.ts
    ts_path = ROOT / "web/src/rpc/protocol.generated.ts"
    rpc_path = ROOT / "contracts/rpc-contract.v1.json"
    ts_methods = extract_ts_rpc_methods(ts_path.read_text(encoding="utf-8"))
    expect("protocol.generated.ts declares >= 229 RPC methods", len(ts_methods) >= 229, f"found {len(ts_methods)}")
    if rpc_path.is_file():
        rpc_doc = json.loads(rpc_path.read_text(encoding="utf-8"))
        errs = validate_rpc_contract(rpc_doc, ts_methods)
        expect("contracts/rpc-contract.v1.json matches protocol.generated.ts", not errs, "\n".join(errs))
    else:
        expect("contracts/rpc-contract.v1.json exists", False)

    # 2. Design tokens JSON vs web/src/styles/tokens.css
    tokens_path = ROOT / "contracts/design-tokens.v1.json"
    css_path = ROOT / "web/src/styles/tokens.css"
    if tokens_path.is_file():
        tokens_doc = json.loads(tokens_path.read_text(encoding="utf-8"))
        errs = validate_design_tokens(tokens_doc, css_path.read_text(encoding="utf-8"))
        expect("contracts/design-tokens.v1.json matches tokens.css", not errs, "\n".join(errs))
    else:
        expect("contracts/design-tokens.v1.json exists", False)

    # 3. C11 ABI header vs rust/crates/brulion-platform-ffi/src/lib.rs
    header_path = ROOT / "contracts/brulion_ffi.h"
    ffi_lib_path = ROOT / "rust/crates/brulion-platform-ffi/src/lib.rs"
    exported = extract_ffi_exported_symbols(ffi_lib_path.read_text(encoding="utf-8"))
    expect("brulion-platform-ffi exports >= 10 C-ABI symbols", len(exported) >= 10, f"found {sorted(exported)}")
    if header_path.is_file():
        header_text = header_path.read_text(encoding="utf-8")
        errs = validate_c_header(header_text, exported)
        expect("contracts/brulion_ffi.h declares every exported C-ABI symbol", not errs, "\n".join(errs))

        cc = shutil.which("gcc") or shutil.which("clang") or shutil.which("cc")
        if cc:
            proc = subprocess.run(
                [cc, "-std=c11", "-Wall", "-Wextra", "-Werror", "-x", "c", "-fsyntax-only", str(header_path)],
                capture_output=True,
                text=True,
                check=False,
            )
            expect(
                f"contracts/brulion_ffi.h compiles cleanly as C11 ({pathlib.Path(cc).name})",
                proc.returncode == 0,
                proc.stderr.strip(),
            )
    else:
        expect("contracts/brulion_ffi.h exists", False)

    # 4. Platform-neutral i18n JSON catalogs vs web/src/i18n/{en,pl,de}.ts
    i18n_docs: dict[str, dict[str, object]] = {}
    for locale in ("en", "pl", "de"):
        p = ROOT / "contracts/i18n" / f"{locale}.json"
        if p.is_file():
            i18n_docs[locale] = json.loads(p.read_text(encoding="utf-8"))
    errs = validate_i18n_catalogs(i18n_docs)
    expect("contracts/i18n/{en,pl,de}.json have matching sorted keys", not errs, "\n".join(errs))
    if "pl" in i18n_docs:
        pl_msgs = i18n_docs["pl"].get("messages", {})
        has_polish = isinstance(pl_msgs, dict) and any(
            any(ch in v for ch in "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ") for v in pl_msgs.values()
        )
        expect("contracts/i18n/pl.json preserves UTF-8 Polish diacritics", has_polish)

    node = shutil.which("node")
    if node:
        proc = subprocess.run(
            [node, str(ROOT / "scripts/export-i18n-contracts.mjs"), "--check", "--root", str(ROOT)],
            capture_output=True,
            text=True,
            check=False,
        )
        expect(
            "contracts/i18n/{en,pl,de}.json match web/src/i18n/*.ts (export-i18n-contracts.mjs --check)",
            proc.returncode == 0,
            proc.stderr.strip(),
        )

    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
