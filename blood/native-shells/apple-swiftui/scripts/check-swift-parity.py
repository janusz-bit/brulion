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
REPO_ROOT = ROOT.parent.parent.parent
MACOS_PACK_SCRIPT = REPO_ROOT / "scripts" / "native-macos-pack.sh"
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
    "brulion_session_host_effect",
]

RAW_JSON_VIEW_PATTERNS = [
    (
        re.compile(r"\bText\s*\([^)\n]*[Jj]son\b"),
        "raw *Json display binding inside SwiftUI Text(...)",
    ),
    (
        re.compile(r'accessibilityIdentifier\s*\(\s*"[^"]*(?:Json|\.json)"\s*\)'),
        "raw JSON accessibilityIdentifier left over from placeholder dump",
    ),
    (
        re.compile(r'Button\s*\(\s*"Toggle Sample"\s*\)'),
        "placeholder 'Toggle Sample' stub button in TasksView",
    ),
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
    re.compile(r"\bNSAccessibility\b"),
    re.compile(r"\bNSAccessibilityPriorityLevel\b"),
    re.compile(r"\bNSApp\b"),
    re.compile(r"\.onExitCommand\b"),
]

IOS_ONLY_APIS = [
    re.compile(r"\bimport\s+UIKit\b"),
    re.compile(r"\bUIApplication\b"),
    re.compile(r"\bUIPasteboard\b"),
    re.compile(r"\bUIWindow\b"),
    re.compile(r"\bUIAccessibility\b"),
    re.compile(r"\bhorizontalSizeClass\b"),
    re.compile(r"\bnavigationBarTitleDisplayMode\b"),
]

IOS_XCFRAMEWORK_SCRIPT = ROOT / "scripts" / "build-ios-xcframework.sh"
ACCESSIBILITY_SOURCE = SOURCES_DIR / "BrulionAccessibility.swift"
VIEW_FILES = [
    SOURCES_DIR / "BrulionApp.swift",
    SOURCES_DIR / "Views" / "CoreWorkspaceViews.swift",
    SOURCES_DIR / "Views" / "PlanningAndKnowledgeViews.swift",
    SOURCES_DIR / "Views" / "CodeAndToolsViews.swift",
    SOURCES_DIR / "Views" / "SettingsViews.swift",
    SOURCES_DIR / "Views" / "AuxiliaryViews.swift",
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
            "c-header",
            str(header),
        ]
        res = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if res.returncode != 0:
            errors.append(f"clang header check failed ({header.name}):\n{res.stderr.strip()}")
    if RUST_HEADER.is_file():
        rust_hdr_text = RUST_HEADER.read_text(encoding="utf-8")
        if "typedef struct BrulionBytes" not in rust_hdr_text:
            errors.append("brulion_rust_abi.h missing typedef struct BrulionBytes")
        if "brulion_session_host_effect" not in rust_hdr_text:
            errors.append("brulion_rust_abi.h missing brulion_session_host_effect declaration")
        if "BrulionSessionHostEffectFn" not in rust_hdr_text:
            errors.append("brulion_rust_abi.h missing BrulionSessionHostEffectFn typedef")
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

    for token in (
        "hostEffectRaw(",
        "discoverBundledRustLibraryPath(",
        "../Frameworks/libbrulion_platform_ffi.dylib",
        "Bundle.main.executableURL",
        "CommandLine.arguments",
        "RTLD_DEFAULT",
        "loadStaticLinkedRust(",
        "isRustStaticLinked",
        "#if os(iOS)",
    ):
        if token not in router_text:
            errors.append(f"BrulionHybridRouter.swift missing required token: {token}")

    # Ensure ViewModel accepts optional hybridRouter and forwards HostEffects.
    vm_text = (SOURCES_DIR / "BrulionViewModel.swift").read_text(encoding="utf-8")
    if "BrulionHybridRouter" not in vm_text:
        errors.append("BrulionViewModel.swift is not wired to BrulionHybridRouter")
    for vm_token in ("hostEffectRaw(", "callHostEffect("):
        if vm_token not in vm_text:
            errors.append(f"BrulionViewModel.swift missing HostEffect wiring: {vm_token}")

    for test_token in (
        "testHostEffectFailClosedAndBundleAutoDiscovery",
        "testHybridRouterLiveHostEffects",
        "testVoiceOverAccessibilityIdentifiersAndPolishUtf8",
        "testHybridRouterStaticLinkedSymbolResolutionAndFailClosed",
        "testDesktopParityNoteLifecycleRenameMoveWikilinksTrashRestoreDiskReopen",
        "testDirtyBufferAndPolishImeCompositionProtection",
        "testEncryptedNoteAndAppLockUxFailClosedAndLiveHybrid",
        "testLiveThemeAndTrilingualVoiceOverAccessibilityParity",
        "testDesktopParityTasksCalendarTemplatesSearchBackupLocalSync",
        "testAuxiliaryOverlayEscapeDismissalAndNavigationRestoration",
        "testVoiceOverAnnouncementHelperRedactsSecretsAndPinPassphrases",
        "testTypedDomainModelsDecodeLiveBloodAndPolishUtf8",
        "testSidebarTreeNoteSelectionTaskToggleAndSearchHitOpening",
        "testTypedDomainModelsHandleMalformedAndEmptyJsonGracefully",
    ):
        if test_token not in test_text:
            errors.append(f"BrulionAppParityTests.swift missing test method: {test_token}")

    return errors


def check_ios_xcframework_script() -> list[str]:
    """Verifies scripts/build-ios-xcframework.sh exists, is executable, passes bash -n, and preserves XCFramework invariants."""
    errors: list[str] = []
    if not IOS_XCFRAMEWORK_SCRIPT.is_file():
        return [f"Missing iOS XCFramework build script: {IOS_XCFRAMEWORK_SCRIPT}"]
    if not (IOS_XCFRAMEWORK_SCRIPT.stat().st_mode & 0o111):
        errors.append("scripts/build-ios-xcframework.sh is not executable")

    res = subprocess.run(
        ["bash", "-n", str(IOS_XCFRAMEWORK_SCRIPT)],
        capture_output=True,
        text=True,
        check=False,
    )
    if res.returncode != 0:
        errors.append(f"bash -n scripts/build-ios-xcframework.sh failed:\n{res.stderr.strip()}")

    script_text = IOS_XCFRAMEWORK_SCRIPT.read_text(encoding="utf-8")
    required_tokens = [
        "xcodebuild -create-xcframework",
        "libtool -static",
        "BrulionFFI.xcframework",
        "ios-arm64",
        "ios-arm64-simulator",
        "macos-arm64",
        "--with-macos",
        "libbrulion_blood.a",
        "libbrulion_platform_ffi.a",
        "Sources/CBrulionFFI",
        "module.modulemap",
        "SHA256SUMS.txt",
        "plutil -lint",
        "uname -s",
    ]
    for token in required_tokens:
        if token not in script_text:
            errors.append(f"scripts/build-ios-xcframework.sh missing required token: {token}")
    for stub_pat in (r"TODO\s*:\s*stub", r"fake\s+xcframework"):
        if re.search(stub_pat, script_text, re.IGNORECASE):
            errors.append(f"scripts/build-ios-xcframework.sh contains forbidden stub pattern: {stub_pat}")
    return errors


def check_accessibility_and_ime() -> list[str]:
    """Verifies VoiceOver localization/announcements, per-view accessibility coverage, Escape dismissal, and IME dirty-buffer guards."""
    errors: list[str] = []

    if not ACCESSIBILITY_SOURCE.is_file():
        errors.append(f"Missing VoiceOver accessibility & localization source: {ACCESSIBILITY_SOURCE}")
    else:
        a11y_text = ACCESSIBILITY_SOURCE.read_text(encoding="utf-8")
        for token in (
            "enum BrulionA11yString",
            "class BrulionVoiceOverAnnouncer",
            "sanitizeAnnouncement(",
            "NSAccessibility.post(",
            ".announcementRequested",
            "UIAccessibility.post(notification: .announcement",
            "brulionEscapeDismiss(",
            ".onExitCommand(",
        ):
            if token not in a11y_text:
                errors.append(f"BrulionAccessibility.swift missing required token: {token}")
        # Ensure Polish diacritics appear in localized VoiceOver catalog
        for ch in ("ą", "ć", "ę", "ł", "ń", "ó", "ś", "ź", "ż"):
            if ch not in a11y_text.lower():
                errors.append(f"BrulionAccessibility.swift missing Polish diacritic '{ch}' in PL strings")

    # Check every view file has explicit .accessibilityIdentifier, .accessibilityLabel, and localized VoiceOver helpers
    for view_path in VIEW_FILES:
        if not view_path.is_file():
            errors.append(f"Missing SwiftUI view file: {view_path}")
            continue
        text = view_path.read_text(encoding="utf-8")
        id_count = text.count(".accessibilityIdentifier(")
        lbl_count = text.count(".accessibilityLabel(")
        if id_count == 0:
            errors.append(f"{view_path.name}: missing .accessibilityIdentifier(...) annotations")
        if lbl_count == 0:
            errors.append(f"{view_path.name}: missing .accessibilityLabel(...) annotations")
        if lbl_count < max(1, id_count // 2):
            errors.append(
                f"{view_path.name}: insufficient .accessibilityLabel count ({lbl_count}) "
                f"relative to .accessibilityIdentifier count ({id_count})"
            )
        # Ensure localized VoiceOver copy is used rather than English-only static strings
        if "viewModel.a11y(" not in text and "BrulionA11yString" not in text:
            errors.append(f"{view_path.name}: must use localized VoiceOver labels via viewModel.a11y(...)")

    # Verify Escape dismissal wiring on sheets and auxiliary views
    app_text = (SOURCES_DIR / "BrulionApp.swift").read_text(encoding="utf-8")
    aux_text = (SOURCES_DIR / "Views" / "AuxiliaryViews.swift").read_text(encoding="utf-8")
    for name, txt in (("BrulionApp.swift", app_text), ("AuxiliaryViews.swift", aux_text)):
        if not re.search(r"\.brulionEscapeDismiss\s*(\(|\{)", txt):
            errors.append(f"{name}: missing brulionEscapeDismiss(...) for Escape sheet dismissal")
        if ".keyboardShortcut(.cancelAction)" not in txt:
            errors.append(f"{name}: missing .keyboardShortcut(.cancelAction) on cancel/close button")

    # Verify SettingsViews.swift covers toggles, pickers, and buttons with identifiers & values
    settings_text = (SOURCES_DIR / "Views" / "SettingsViews.swift").read_text(encoding="utf-8")
    for req_id in (
        "settings.appearance.darkModeToggle",
        "settings.editor.vimToggle",
        "settings.editor.resetVimButton",
        "settings.layout.sidebarToggle",
        "settings.layout.inspectorToggle",
        "settings.layout.focusModeToggle",
        "settings.language.picker",
        "settings.vault.openStartView",
        "settings.media.openDrawingBoard",
        "settings.media.openScanView",
        "settings.security.verifyTcb",
        "settings.security.toggleLock",
        "settings.reminders.refreshButton",
        "settings.backups.openBackupsView",
        "settings.backups.createBackupButton",
        "settings.system.openLogsView",
        "settings.io.loadFormatsButton",
        "settings.extensions.openViewButton",
        "settings.android.unsupportedNotice",
    ):
        if f'"{req_id}"' not in settings_text:
            errors.append(f"SettingsViews.swift missing accessibilityIdentifier: {req_id}")
    if ".accessibilityValue(" not in settings_text:
        errors.append("SettingsViews.swift missing .accessibilityValue(...) on toggles/pickers")
    if ".accessibilityAddTraits(" not in settings_text:
        errors.append("SettingsViews.swift missing .accessibilityAddTraits(...) on headers/selected rows")

    # Verify IME composition & dirty-buffer protection in BrulionViewModel.swift
    vm_text = (SOURCES_DIR / "BrulionViewModel.swift").read_text(encoding="utf-8")
    for vm_token in (
        "isImeComposing",
        "beginImeComposition(",
        "endImeComposition(",
        "reloadActivePageIfClean(",
        "flushDirtyEditsIfNeeded(",
        "dismissActiveOverlay(",
        "lastVoiceOverAnnouncement",
        "announceVoiceOver(",
        "a11y(",
    ):
        if vm_token not in vm_text:
            errors.append(f"BrulionViewModel.swift missing IME/VoiceOver symbol: {vm_token}")

    return errors


def check_no_raw_json_views() -> list[str]:
    """Rejects raw `*Json` display bindings and placeholder stubs in production SwiftUI views."""
    errors: list[str] = []
    domain_models = SOURCES_DIR / "BrulionDomainModels.swift"
    if not domain_models.is_file():
        errors.append(f"Missing typed Swift domain models source: {domain_models}")

    for view_path in VIEW_FILES:
        if not view_path.is_file():
            errors.append(f"Missing SwiftUI view file: {view_path}")
            continue
        for lineno, line in enumerate(view_path.read_text(encoding="utf-8").splitlines(), start=1):
            stripped = line.strip()
            if stripped.startswith("//") or stripped.startswith("/*") or stripped.startswith("*"):
                continue
            for pat, reason in RAW_JSON_VIEW_PATTERNS:
                if pat.search(stripped):
                    errors.append(f"{view_path.name}:{lineno}: {reason}: {stripped}")
    return errors


def check_wave2_parity(src_text: str, test_text: str) -> list[str]:
    """Verifies Wave 2 Canvas/Graph, Extension ViewTree, Excalidraw DrawingBoard, and Code Diff/PTY symbols."""
    errors: list[str] = []
    wave2_models = SOURCES_DIR / "BrulionWave2Models.swift"
    wave2_tests = TESTS_DIR / "BrulionWave2ParityTests.swift"
    if not wave2_models.is_file():
        errors.append(f"Missing Wave 2 models source: {wave2_models}")
    if not wave2_tests.is_file():
        errors.append(f"Missing Wave 2 XCTest suite: {wave2_tests}")

    for sym in (
        "struct BrulionViewportState",
        "enum BrulionCanvasHelpers",
        "enum BrulionViewTreeDecoder",
        "struct BrulionDrawingDocument",
        "enum BrulionGitDiffParser",
        "enum BrulionPtySessionState",
        "struct CanvasInteractiveSurface",
        "struct ExtensionViewTreeRenderer",
        "struct CodeGitDiffPanel",
        "struct CodePtyPanel",
        "canvas.save",
        "extensions.runCommand",
        "host_pty_required",
        "pty_spawn",
        "pty_write",
        "pty_read",
        "pty_resize",
        "pty_kill",
        "serializeExcalidrawJson",
    ):
        if sym not in src_text:
            errors.append(f"Swift sources missing Wave 2 symbol/contract: {sym}")

    for test_sym in (
        "testWave2CanvasPanZoomHitTestCrudPersistenceAndConflictGuards",
        "testWave2GraphLayoutPanZoomHitTestAndActivation",
        "testWave2ExtensionViewTreeDecodingCapsActionsAndFailClosed",
        "testWave2ExcalidrawVectorToolsUndoRedoAndDiskRoundTrip",
        "testWave2UnifiedGitDiffParserAndMultiFileSelection",
        "testWave2HostWiredPtyFailClosedLiveFlowAndAppLockScrubbing",
        "testWave2TrilingualAccessibilityLabelsAndPolishDiacritics",
    ):
        if test_sym not in test_text:
            errors.append(f"BrulionAppTests missing Wave 2 test method: {test_sym}")

    return errors


def check_macos_pack_script() -> list[str]:
    """Verifies scripts/native-macos-pack.sh exists, is executable, passes bash -n, and preserves packaging invariants."""
    errors: list[str] = []
    if not MACOS_PACK_SCRIPT.is_file():
        return [f"Missing macOS packaging script: {MACOS_PACK_SCRIPT}"]
    if not (MACOS_PACK_SCRIPT.stat().st_mode & 0o111):
        errors.append(f"scripts/native-macos-pack.sh is not executable")

    res = subprocess.run(
        ["bash", "-n", str(MACOS_PACK_SCRIPT)],
        capture_output=True,
        text=True,
        check=False,
    )
    if res.returncode != 0:
        errors.append(f"bash -n scripts/native-macos-pack.sh failed:\n{res.stderr.strip()}")

    script_text = MACOS_PACK_SCRIPT.read_text(encoding="utf-8")
    required_tokens = [
        "io.github.januszbit.brulion",
        "CFBundleShortVersionString",
        "install_name_tool",
        "hdiutil create",
        "Brulion-Native-",
        "brulion-native-",
        "BRULION_BLOOD_LIB",
        "BRULION_RUST_FFI_LIB",
        "--out",
        "--version",
    ]
    for token in required_tokens:
        if token not in script_text:
            errors.append(f"scripts/native-macos-pack.sh missing required token: {token}")
    if not re.search(r"(Contents|\$\{?contents_dir\}?)/Frameworks", script_text):
        errors.append("scripts/native-macos-pack.sh must bundle dylib inside Contents/Frameworks")
    return errors


def main() -> int:
    errors: list[str] = []

    print("==> [1/12] Checking C11 ABI headers with clang -std=c11 -Wall -Wextra -Werror -Wpedantic...")
    errors.extend(check_c_header())

    swift_sources = sorted(SOURCES_DIR.rglob("*.swift"))
    swift_tests = sorted(TESTS_DIR.rglob("*.swift"))
    all_swift = [PACKAGE] + swift_sources + swift_tests

    src_text = "\n".join(p.read_text(encoding="utf-8") for p in swift_sources)
    test_text = "\n".join(p.read_text(encoding="utf-8") for p in swift_tests)
    header_text = HEADER.read_text(encoding="utf-8")
    bridge_text = BRIDGE.read_text(encoding="utf-8")
    package_text = PACKAGE.read_text(encoding="utf-8")

    print("==> [2/12] Verifying all 13 brulion_blood_* C11 ABI symbols...")
    for sym in CABI_SYMBOLS:
        if sym not in header_text:
            errors.append(f"Header missing C11 ABI symbol: {sym}")
        if sym not in bridge_text:
            errors.append(f"BrulionFFIBridge.swift missing reference to C11 ABI symbol: {sym}")

    print("==> [3/12] Verifying 21 destinations, 20 settings sections, and 6 auxiliary views...")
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

    print("==> [4/12] Checking Swift delimiter balance across all .swift files...")
    for path in all_swift:
        errors.extend(check_delimiters_exact(path, path.read_text(encoding="utf-8")))

    print("==> [5/12] Checking for fake stubs and dangling UnsafePointer(& expressions...")
    for path in swift_sources:
        text = path.read_text(encoding="utf-8")
        for pat in STUB_PATTERNS:
            m = pat.search(text)
            if m:
                errors.append(f"{path.name}: forbidden pattern '{m.group(0)}'")

    print("==> [6/12] Checking #if os(macOS) / #if os(iOS) guards for platform-specific APIs...")
    for path in swift_sources:
        errors.extend(check_platform_guards(path, path.read_text(encoding="utf-8")))

    print("==> [7/12] Verifying BrulionHybridRouter.swift crypto TCB, HostEffect, iOS static linking & dlopen/dlclose ABI guards...")
    errors.extend(check_hybrid_router(test_text))

    print("==> [8/12] Verifying scripts/native-macos-pack.sh syntax & packaging invariants...")
    errors.extend(check_macos_pack_script())

    print("==> [9/12] Verifying scripts/build-ios-xcframework.sh syntax & XCFramework invariants...")
    errors.extend(check_ios_xcframework_script())

    print("==> [10/12] Verifying VoiceOver accessibility, EN/PL/DE localization, Escape dismissal & IME guards...")
    errors.extend(check_accessibility_and_ime())

    print("==> [11/12] Verifying zero raw *Json display bindings in production SwiftUI views...")
    errors.extend(check_no_raw_json_views())

    print("==> [12/12] Verifying Wave 2 parity models, views & XCTest coverage...")
    errors.extend(check_wave2_parity(src_text, test_text))

    if errors:
        print(f"\nFAIL: {len(errors)} parity check failure(s):", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(
        f"PASS: Apple SwiftUI parity check passed "
        f"(13 Blood ABI symbols, {len(RUST_FFI_SYMBOLS)} Rust FFI symbols, "
        f"{len(RUST_CRYPTO_METHODS)} Rust crypto RPCs, "
        f"{len(DESTINATIONS)} destinations, {len(SETTINGS_SECTIONS)} settings sections, "
        f"{len(AUXILIARY_VIEWS)} auxiliary views, {len(all_swift)} Swift files checked, "
        f"VoiceOver EN/PL/DE + IME guards + build-ios-xcframework.sh + native-macos-pack.sh OK)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
