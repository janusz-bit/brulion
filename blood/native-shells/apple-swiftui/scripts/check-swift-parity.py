#!/usr/bin/env python3
"""Static parity & safety verifier for the Apple SwiftUI shell (`blood/native-shells/apple-swiftui/`).

Runs cleanly on Linux without requiring the Swift compiler / Xcode:
1. Strict C11 header syntax check via `clang -std=c11 -Wall -Wextra -Werror -Wpedantic`.
2. All 21 canonical `DestinationKind` raw IDs present in Swift sources & tests.
3. All 20 canonical `SettingsSectionId` raw IDs present in Swift sources & tests.
4. All 6 canonical auxiliary view names present in Swift sources & tests.
5. All 13 `brulion_blood_*` C11 ABI symbols present in header AND `BrulionFFIBridge.swift`.
6. String/comment-aware Swift delimiter balance check (`{}`, `()`, `[]`) across all `.swift` files.
7. Zero fake stub patterns and no dangling `UnsafePointer(&` inside Swift sources.
8. Proper `#if os(macOS)` / `#if os(iOS)` guards around AppKit / UIKit-only APIs.
"""

from __future__ import annotations

import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
HEADER = ROOT / "Sources" / "CBrulionFFI" / "brulion_blood_ffi.h"
RUST_HEADER = ROOT / "Sources" / "CBrulionFFI" / "brulion_rust_abi.h"
SOURCES_DIR = ROOT / "Sources" / "BrulionApp"
BRIDGE = SOURCES_DIR / "BrulionFFIBridge.swift"
HYBRID_ROUTER = SOURCES_DIR / "BrulionHybridRouter.swift"
TESTS_DIR = ROOT / "Tests" / "BrulionAppTests"
PACKAGE = ROOT / "Package.swift"

DESTINATIONS = [
    "journal",
    "calendar",
    "tasks",
    "flashcards",
    "habits",
    "gym",
    "canvas",
    "bases",
    "allPages",
    "tags",
    "graph",
    "search",
    "attachments",
    "agents",
    "projects",
    "extensions",
    "extension",
    "settings",
    "page",
    "pdf",
    "webViewer",
]

SETTINGS_SECTIONS = [
    "appearance",
    "editor",
    "layout",
    "shortcuts",
    "language",
    "vault",
    "sync",
    "ai",
    "media",
    "security",
    "reminders",
    "backups",
    "system",
    "about",
    "integrations",
    "automation",
    "io",
    "publish",
    "extensions",
    "android",
]

AUXILIARY_VIEWS = [
    "StartView",
    "IntroView",
    "DrawingBoard",
    "ScanView",
    "BackupsView",
    "LogsView",
]

CABI_SYMBOLS = [
    "brulion_blood_abi_version",
    "brulion_blood_version",
    "brulion_blood_design_tokens_json",
    "brulion_blood_session_new_memory",
    "brulion_blood_session_new_disk",
    "brulion_blood_session_free",
    "brulion_blood_session_rpc_call",
    "brulion_blood_session_poll_events",
    "brulion_blood_session_persistence_rev",
    "brulion_blood_session_host_call",
    "brulion_blood_session_ui_action",
    "brulion_blood_session_ui_state",
    "brulion_blood_i18n_translate",
]

RUST_CRYPTO_METHODS = [
    "encryption.status",
    "encryption.unlockNote",
    "encryption.lockNote",
    "encryption.encryptNote",
    "encryption.decryptNotePermanently",
    "encryption.encryptInline",
    "encryption.decryptInline",
    "lock.status",
    "lock.unlock",
    "lock.lock",
    "lock.configure",
    "lock.activity",
]

RUST_FFI_SYMBOLS = [
    "brulion_ffi_abi_version",
    "brulion_bytes_free",
    "brulion_session_new_memory",
    "brulion_session_new",
    "brulion_session_free",
    "brulion_session_rpc_call",
]

STUB_PATTERNS = [
    re.compile(r"TODO\s*:\s*stub", re.IGNORECASE),
    re.compile(r"FIXME\s*:\s*stub", re.IGNORECASE),
    re.compile(r'return\s+"\{\}"'),
    re.compile(r'return\s+"\{\\"ok\\":\s*true\}"'),
    re.compile(r'fatalError\s*\(\s*"(stub|not implemented)', re.IGNORECASE),
    re.compile(r"UnsafePointer\s*\(\s*&"),
]

MACOS_ONLY_APIS = [
    re.compile(r"\bimport\s+AppKit\b"),
    re.compile(r"\bNSApplication\b"),
    re.compile(r"\bNSApplicationDelegate\b"),
    re.compile(r"\bNSApplicationDelegateAdaptor\b"),
    re.compile(r"\bNSPasteboard\b"),
    re.compile(r"\bNSWindow\b"),
]

IOS_ONLY_APIS = [
    re.compile(r"\bimport\s+UIKit\b"),
    re.compile(r"\bUIApplication\b"),
    re.compile(r"\bUIPasteboard\b"),
    re.compile(r"\bUIWindow\b"),
    re.compile(r"\bhorizontalSizeClass\b"),
    re.compile(r"\bnavigationBarTitleDisplayMode\b"),
]


def check_c_header() -> list[str]:
    errors: list[str] = []
    for header in (HEADER, RUST_HEADER):
        if not header.is_file():
            errors.append(f"Missing header: {header}")
            continue
        cmd = [
            "clang",
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wpedantic",
            "-fsyntax-only",
            "-x",
            "c",
            str(header),
        ]
        res = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if res.returncode != 0:
            errors.append(f"clang header check failed ({header.name}):\n{res.stderr.strip()}")
    if RUST_HEADER.is_file():
        rust_hdr_text = RUST_HEADER.read_text(encoding="utf-8")
        if "typedef struct BrulionBytes" not in rust_hdr_text:
            errors.append("brulion_rust_abi.h missing typedef struct BrulionBytes")
        if re.search(r"\bextern\s+(?!\"C\")", rust_hdr_text):
            errors.append(
                "brulion_rust_abi.h must not declare linked extern functions (use dlopen/dlsym)"
            )
    return errors


def check_delimiters_exact(path: pathlib.Path, source: str) -> list[str]:
    """Exact stack-based Swift lexer handling nested parens inside string interpolations."""
    errors: list[str] = []
    n = len(source)
    i = 0
    line = 1
    # Stack holds either (open_char, line) or ("INTERP", line, hashes, multiline)
    stack: list[tuple] = []
    matching = {"}": "{", ")": "(", "]": "["}

    def enter_string(hashes: int, multiline: bool) -> str | None:
        nonlocal i, line
        delim = '"' * (3 if multiline else 1) + "#" * hashes
        esc = "\\" + "#" * hashes
        while i < n:
            if source.startswith(delim, i):
                i += len(delim)
                return None
            if source[i] == "\n":
                line += 1
                i += 1
                continue
            if source[i] == "\\":
                if source.startswith(esc + "(", i):
                    start_line = line
                    i += len(esc) + 1
                    stack.append(("INTERP", start_line, hashes, multiline))
                    return "INTERP"
                if source.startswith(esc, i):
                    step = len(esc)
                    if i + step < n:
                        if source[i + step] == "\n":
                            line += 1
                        i += step + 1
                    else:
                        i += step
                    continue
            i += 1
        return f"unterminated string literal"

    while i < n:
        ch = source[i]
        if ch == "\n":
            line += 1
            i += 1
            continue
        if ch == "/" and i + 1 < n and source[i + 1] == "/":
            nl = source.find("\n", i + 2)
            i = n if nl == -1 else nl
            continue
        if ch == "/" and i + 1 < n and source[i + 1] == "*":
            depth = 1
            start_line = line
            i += 2
            while i < n and depth > 0:
                if source[i] == "\n":
                    line += 1
                    i += 1
                elif source[i] == "/" and i + 1 < n and source[i + 1] == "*":
                    depth += 1
                    i += 2
                elif source[i] == "*" and i + 1 < n and source[i + 1] == "/":
                    depth -= 1
                    i += 2
                else:
                    i += 1
            if depth != 0:
                errors.append(f"{path.name}:{start_line}: unterminated block comment")
            continue
        if ch == "#" or ch == '"':
            hashes = 0
            j = i
            while j < n and source[j] == "#":
                hashes += 1
                j += 1
            if j < n and source[j] == '"':
                multiline = source.startswith('"""', j)
                i = j + (3 if multiline else 1)
                res = enter_string(hashes, multiline)
                if res and res != "INTERP":
                    errors.append(f"{path.name}:{line}: {res}")
                    return errors
                continue
            if ch == "#":
                i += 1
                continue
        if ch in "{([":
            stack.append((ch, line))
            i += 1
            continue
        if ch in "})]":
            if not stack:
                errors.append(f"{path.name}:{line}: unexpected '{ch}'")
                return errors
            top = stack.pop()
            if top[0] == "INTERP":
                if ch != ")":
                    errors.append(
                        f"{path.name}:{line}: mismatched '{ch}' closing string interpolation from line {top[1]}"
                    )
                    return errors
                i += 1
                res = enter_string(top[2], top[3])
                if res and res != "INTERP":
                    errors.append(f"{path.name}:{line}: {res}")
                    return errors
                continue
            if top[0] != matching[ch]:
                errors.append(
                    f"{path.name}:{line}: mismatched '{ch}' closing '{top[0]}' from line {top[1]}"
                )
                return errors
            i += 1
            continue
        i += 1

    if stack:
        top = stack[-1]
        errors.append(f"{path.name}:{top[1]}: unclosed '{top[0]}'")
    return errors


def check_platform_guards(path: pathlib.Path, source: str) -> list[str]:
    """Ensures AppKit APIs are guarded by `#if os(macOS)` and UIKit APIs by `#if os(iOS)`."""
    errors: list[str] = []
    cond_stack: list[str] = []
    for lineno, line in enumerate(source.splitlines(), start=1):
        stripped = line.strip()
        if stripped.startswith("#if "):
            cond_stack.append(stripped)
            continue
        if stripped.startswith("#elseif "):
            if cond_stack:
                cond_stack[-1] = stripped
            continue
        if stripped.startswith("#else"):
            if cond_stack:
                prev = cond_stack[-1]
                if "os(iOS)" in prev:
                    cond_stack[-1] = "#else_from_ios"
                elif "os(macOS)" in prev:
                    cond_stack[-1] = "#else_from_macos"
                else:
                    cond_stack[-1] = "#else"
            continue
        if stripped.startswith("#endif"):
            if cond_stack:
                cond_stack.pop()
            continue

        # Ignore comments
        if stripped.startswith("//") or stripped.startswith("/*") or stripped.startswith("*"):
            continue

        in_macos = any("os(macOS)" in c or c == "#else_from_ios" for c in cond_stack)
        in_ios = any("os(iOS)" in c or c == "#else_from_macos" for c in cond_stack)

        for pat in MACOS_ONLY_APIS:
            if pat.search(stripped) and not in_macos:
                errors.append(
                    f"{path.name}:{lineno}: unguarded macOS-only API ({pat.pattern}): {stripped}"
                )
        for pat in IOS_ONLY_APIS:
            if pat.search(stripped) and not in_ios:
                errors.append(
                    f"{path.name}:{lineno}: unguarded iOS-only API ({pat.pattern}): {stripped}"
                )
    return errors


def check_hybrid_router(test_text: str) -> list[str]:
    """Verifies dynamic Rust FFI hybrid routing, all 12 crypto RPCs, and RAII cleanup."""
    errors: list[str] = []
    if not HYBRID_ROUTER.is_file():
        return [f"Missing hybrid router source: {HYBRID_ROUTER}"]
    router_text = HYBRID_ROUTER.read_text(encoding="utf-8")

    # All 12 encryption.* and lock.* RPCs must be listed in both router and parity tests.
    for method in RUST_CRYPTO_METHODS:
        if f'"{method}"' not in router_text:
            errors.append(f"BrulionHybridRouter.swift missing crypto RPC method: {method}")
        if f'"{method}"' not in test_text:
            errors.append(f"BrulionAppParityTests.swift missing crypto RPC method: {method}")

    # Namespace prefix checks must fail closed for any future encryption.* / lock.* method.
    for prefix in ('hasPrefix("encryption.")', 'hasPrefix("lock.")'):
        if prefix not in router_text:
            errors.append(f"BrulionHybridRouter.swift missing namespace check: {prefix}")

    if "delegate_rust_ffi" not in router_text:
        errors.append("BrulionHybridRouter.swift missing fail-closed delegate_rust_ffi response")

    if "BRULION_RUST_FFI_LIB" not in router_text:
        errors.append("BrulionHybridRouter.swift missing BRULION_RUST_FFI_LIB env var lookup")

    if "@convention(c)" not in router_text:
        errors.append("BrulionHybridRouter.swift missing @convention(c) C-ABI function pointer types")
    conv_c_count = router_text.count("@convention(c)")
    if conv_c_count < len(RUST_FFI_SYMBOLS):
        errors.append(
            f"BrulionHybridRouter.swift expected >= {len(RUST_FFI_SYMBOLS)} @convention(c) "
            f"signatures, found {conv_c_count}"
        )

    if "BrulionBytes" not in router_text:
        errors.append("BrulionHybridRouter.swift missing BrulionBytes ABI struct reference")

    for sym in RUST_FFI_SYMBOLS:
        if f'"{sym}"' not in router_text:
            errors.append(f"BrulionHybridRouter.swift missing dlsym lookup for: {sym}")

    for dl_fn in ("dlopen(", "dlsym(", "dlclose("):
        if dl_fn not in router_text:
            errors.append(f"BrulionHybridRouter.swift missing dynamic loader call: {dl_fn}")

    if "defer" not in router_text or "bytesFreeFn(" not in router_text:
        errors.append("BrulionHybridRouter.swift must release BrulionBytes via defer + brulion_bytes_free")

    # Ensure ViewModel accepts optional hybridRouter.
    vm_text = (SOURCES_DIR / "BrulionViewModel.swift").read_text(encoding="utf-8")
    if "BrulionHybridRouter" not in vm_text:
        errors.append("BrulionViewModel.swift is not wired to BrulionHybridRouter")

    return errors


def main() -> int:
    errors: list[str] = []

    print("==> [1/7] Checking C11 ABI headers with clang -std=c11 -Wall -Wextra -Werror -Wpedantic...")
    errors.extend(check_c_header())

    swift_sources = sorted(SOURCES_DIR.rglob("*.swift"))
    swift_tests = sorted(TESTS_DIR.rglob("*.swift"))
    all_swift = [PACKAGE] + swift_sources + swift_tests

    src_text = "\n".join(p.read_text(encoding="utf-8") for p in swift_sources)
    test_text = "\n".join(p.read_text(encoding="utf-8") for p in swift_tests)
    header_text = HEADER.read_text(encoding="utf-8")
    bridge_text = BRIDGE.read_text(encoding="utf-8")
    package_text = PACKAGE.read_text(encoding="utf-8")

    print("==> [2/7] Verifying all 13 brulion_blood_* C11 ABI symbols...")
    for sym in CABI_SYMBOLS:
        if sym not in header_text:
            errors.append(f"Header missing C11 ABI symbol: {sym}")
        if sym not in bridge_text:
            errors.append(f"BrulionFFIBridge.swift missing reference to C11 ABI symbol: {sym}")

    print("==> [3/7] Verifying 21 destinations, 20 settings sections, and 6 auxiliary views...")
    dest_file = SOURCES_DIR / "BrulionDestinations.swift"
    dest_text = dest_file.read_text(encoding="utf-8") if dest_file.is_file() else ""
    for dest in DESTINATIONS:
        case_pat = rf"\bcase\s+`?{re.escape(dest)}`?\b"
        if not re.search(case_pat, dest_text):
            errors.append(f"BrulionDestinations.swift missing DestinationKind case: {dest}")
        if f'"{dest}"' not in test_text:
            errors.append(f"BrulionAppParityTests.swift missing destination ID: {dest}")
        if not re.search(rf"\.{re.escape(dest)}\s*:", src_text):
            errors.append(f"Swift sources missing switch arm for destination: .{dest}")

    for sec in SETTINGS_SECTIONS:
        case_pat = rf"\bcase\s+{re.escape(sec)}\b"
        if not re.search(case_pat, dest_text):
            errors.append(f"BrulionDestinations.swift missing SettingsSectionId case: {sec}")
        if f'"{sec}"' not in test_text:
            errors.append(f"BrulionAppParityTests.swift missing settings section ID: {sec}")
        if not re.search(rf"\.{re.escape(sec)}\s*:", src_text):
            errors.append(f"Swift sources missing switch arm for settings section: .{sec}")

    for aux in AUXILIARY_VIEWS:
        if f'"{aux}"' not in src_text:
            errors.append(f"Swift sources missing auxiliary view ID: {aux}")
        if f"struct {aux}:" not in src_text:
            errors.append(f"Swift sources missing SwiftUI struct definition: struct {aux}")
        if f'"{aux}"' not in test_text:
            errors.append(f"BrulionAppParityTests.swift missing auxiliary view ID: {aux}")

    if "BrulionAppTests" not in package_text:
        errors.append("Package.swift missing BrulionAppTests target")

    print("==> [4/7] Checking Swift delimiter balance across all .swift files...")
    for path in all_swift:
        errors.extend(check_delimiters_exact(path, path.read_text(encoding="utf-8")))

    print("==> [5/7] Checking for fake stubs and dangling UnsafePointer(& expressions...")
    for path in swift_sources:
        text = path.read_text(encoding="utf-8")
        for pat in STUB_PATTERNS:
            m = pat.search(text)
            if m:
                errors.append(f"{path.name}: forbidden pattern '{m.group(0)}'")

    print("==> [6/7] Checking #if os(macOS) / #if os(iOS) guards for platform-specific APIs...")
    for path in swift_sources:
        errors.extend(check_platform_guards(path, path.read_text(encoding="utf-8")))

    print("==> [7/7] Verifying BrulionHybridRouter.swift crypto TCB routing & dlopen/dlclose ABI guards...")
    errors.extend(check_hybrid_router(test_text))

    if errors:
        print(f"\nFAIL: {len(errors)} parity check failure(s):", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(
        f"PASS: Apple SwiftUI parity check passed "
        f"(13 Blood ABI symbols, {len(RUST_CRYPTO_METHODS)} Rust crypto RPCs, "
        f"{len(DESTINATIONS)} destinations, {len(SETTINGS_SECTIONS)} settings sections, "
        f"{len(AUXILIARY_VIEWS)} auxiliary views, {len(all_swift)} Swift files checked)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
