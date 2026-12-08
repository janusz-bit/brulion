#!/usr/bin/env bash
# scripts/tauri-android-signing.py: patches Tauri's generated app/build.gradle.kts with release
# signing and APK-only native library compression (useLegacyPackaging = true for APKs, false for
# AAB bundles), validates structure, is idempotent, and upgrades signing-only files cleanly.
set -uo pipefail
script=${1:-scripts/tauri-android-signing.py}
command -v python3 >/dev/null || { echo "SKIP   : no python3"; exit 77; }

python3 - "$script" <<'PY'
import importlib.util
import pathlib
import sys
import tempfile

script_path = pathlib.Path(sys.argv[1])
spec = importlib.util.spec_from_file_location("tauri_android_signing", script_path)
tas = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tas)

TEMPLATE = """import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

android {
    compileSdk = 37
    namespace = "io.github.januszbit.brulion"
    defaultConfig {
        applicationId = "io.github.januszbit.brulion"
        minSdk = 24
        targetSdk = 37
    }
    buildTypes {
        getByName("debug") {
            isDebuggable = true
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
            }
        }
        getByName("release") {
            optimization {
                enable = true
            }
        }
    }
}
"""

failures = 0


def check(desc: str, cond: bool) -> None:
    global failures
    if cond:
        print(f"PASS   : {desc}")
    else:
        print(f"FAIL!  : {desc}")
        failures += 1


patched, changes = tas.patch_text(TEMPLATE)
check("fresh template patched", bool(changes) and tas.is_patched(patched))
check("patched template verifies cleanly", tas.verify_text(patched) == [])
check(
    "APK-only useLegacyPackaging injected",
    "useLegacyPackaging" in patched and 'it.contains("bundle", ignoreCase = true)' in patched,
)

patched2, changes2 = tas.patch_text(patched)
check("patch is idempotent", patched2 == patched and changes2 == [])

# Upgrade from legacy signing-only file (before brulion-packaging block existed)
pkg_start = patched.index(tas.MARK_PKG_BEGIN)
pkg_end = patched.index(tas.MARK_PKG_END) + len(tas.MARK_PKG_END)
legacy = patched[:pkg_start] + patched[pkg_end + 1 :]
check("legacy signing-only file reported as incomplete", not tas.is_patched(legacy))
upgraded, up_changes = tas.patch_text(legacy)
check(
    "legacy file upgraded with packaging block only",
    len(up_changes) == 1 and "useLegacyPackaging" in up_changes[0] and tas.verify_text(upgraded) == [],
)

with tempfile.TemporaryDirectory() as td:
    gf = pathlib.Path(td) / "build.gradle.kts"
    gf.write_text(TEMPLATE, encoding="utf-8")
    check("cmd_check returns 1 before patch", tas.cmd_check(gf) == 1)
    check("cmd_patch returns 0", tas.cmd_patch(gf) == 0)
    check("cmd_check returns 0 after patch", tas.cmd_check(gf) == 0)
    check("cmd_patch idempotent on disk", tas.cmd_patch(gf) == 0)

sys.exit(1 if failures else 0)
PY
