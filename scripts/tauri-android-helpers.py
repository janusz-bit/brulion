#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Helpers for fast, staged Tauri v2 Android builds (local and GitHub Actions).

Subcommands:
  deps-hash              SHA-256 of external Cargo.lock dependencies + toolchain + release profile
                         (ignores local workspace version bumps so release tags keep warm caches).
  write-metadata         Generate app/tauri.properties and app/src/main/assets/tauri.conf.json
                         matching `tauri android build`.
  relocate-plugins       Make src-tauri/gen/android/tauri.settings.gradle portable across CI runners
                         by vendoring Cargo-registry Android plugin dirs into gen/android/tauri-plugins/.
  restore-local-plugins  Restore .tauri/tauri-api for repo-local Android plugins on the package runner.
  verify-package         Verify ABIs (and optional .so DEFLATE compression) inside a built APK or AAB,
                         and that WebView debugging is compiled in only where asked for
                         (--webview-debugging forbid|require; release builds forbid it).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import tempfile
import tomllib
import zipfile
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_LOCK = REPO_ROOT / "src-tauri" / "Cargo.lock"
DEFAULT_TOOLCHAIN = REPO_ROOT / "src-tauri" / "rust-toolchain.toml"
DEFAULT_MANIFEST = REPO_ROOT / "src-tauri" / "Cargo.toml"
DEFAULT_TAURI_CONF = REPO_ROOT / "src-tauri" / "tauri.conf.json"
DEFAULT_ANDROID_CONF = REPO_ROOT / "src-tauri" / "tauri.android.conf.json"
DEFAULT_GEN_DIR = REPO_ROOT / "src-tauri" / "gen" / "android"

PROJECT_DIR_RE = re.compile(
    r"""^(?P<prefix>[ \t]*project\(\s*':(?P<name>[^']+)'\s*\)\.projectDir\s*=\s*new\s+File\()(?P<arg>.*)\)(?P<suffix>[ \t]*)$"""
)
SEMVER_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)(?:[-+].*)?$")


def atomic_write(path: Path, data: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as fh:
            fh.write(data)
        os.chmod(tmp, 0o644)
        os.replace(tmp, path)
    except BaseException:
        if os.path.exists(tmp):
            os.unlink(tmp)
        raise


def json_merge_patch(target: Any, patch: Any) -> Any:
    """RFC 7396 JSON Merge Patch (same merge semantics as Tauri CLI config overlays)."""
    if not isinstance(patch, dict):
        return patch
    result = dict(target) if isinstance(target, dict) else {}
    for key, value in patch.items():
        if value is None:
            result.pop(key, None)
        else:
            result[key] = json_merge_patch(result.get(key), value)
    return result


def parse_config_overlay(raw: str) -> Any:
    candidate = Path(raw)
    if candidate.is_file():
        return json.loads(candidate.read_text(encoding="utf-8"))
    try:
        return json.loads(raw)
    except json.JSONDecodeError as err:
        raise ValueError(f"--config value {raw!r} is neither an existing JSON file nor valid JSON: {err}") from err


def compute_deps_hash(lock_path: Path, toolchain_path: Path, manifest_path: Path) -> str:
    """Hash external Cargo.lock packages + rust-toolchain + release profile + [lib]."""
    lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    external_pkgs = sorted(
        (
            pkg.get("name", ""),
            pkg.get("version", ""),
            pkg.get("source", ""),
            pkg.get("checksum", ""),
        )
        for pkg in lock.get("package", [])
        if "source" in pkg
    )
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    payload = {
        "external_packages": external_pkgs,
        "toolchain": toolchain_path.read_text(encoding="utf-8").strip() if toolchain_path.is_file() else "",
        "profile_release": manifest.get("profile", {}).get("release", {}),
        "lib": manifest.get("lib", {}),
    }
    encoded = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def compute_version_code(config: dict[str, Any]) -> int:
    android_cfg = config.get("bundle", {}).get("android", {})
    explicit = android_cfg.get("versionCode")
    if explicit is not None:
        code = int(explicit)
        if not (1 <= code <= 2_100_000_000):
            raise ValueError(f"bundle.android.versionCode {code} is out of range (1..=2100000000)")
        return code
    version = str(config.get("version", "")).strip()
    m = SEMVER_RE.match(version)
    if not m:
        raise ValueError(f"cannot derive Android versionCode from version {version!r}")
    major, minor, patch = (int(m.group(i)) for i in (1, 2, 3))
    code = major * 1_000_000 + minor * 1_000 + patch
    if not (1 <= code <= 2_100_000_000):
        raise ValueError(f"derived Android versionCode {code} from {version!r} is out of range")
    return code


def load_merged_config(
    tauri_conf: Path,
    android_conf: Path | None,
    config_overlays: list[str],
) -> tuple[dict[str, Any], dict[str, Any] | None]:
    merged = json.loads(tauri_conf.read_text(encoding="utf-8"))
    if android_conf is not None and android_conf.is_file():
        merged = json_merge_patch(merged, json.loads(android_conf.read_text(encoding="utf-8")))
    override_combined: dict[str, Any] | None = None
    for raw in config_overlays:
        overlay = parse_config_overlay(raw)
        merged = json_merge_patch(merged, overlay)
        override_combined = (
            overlay if override_combined is None else json_merge_patch(override_combined, overlay)
        )
    return merged, override_combined


def cmd_deps_hash(args: argparse.Namespace) -> int:
    print(compute_deps_hash(args.lock, args.toolchain, args.manifest))
    return 0


def cmd_write_metadata(args: argparse.Namespace) -> int:
    merged, _ = load_merged_config(args.tauri_conf, args.android_conf, args.config or [])
    version = str(merged.get("version", "")).strip()
    if not version:
        print("error: merged Tauri config has no version", file=sys.stderr)
        return 1
    version_code = compute_version_code(merged)

    gen_dir: Path = args.gen_dir
    props_path = gen_dir / "app" / "tauri.properties"
    props_content = (
        "// THIS IS AN AUTOGENERATED FILE. DO NOT EDIT THIS FILE DIRECTLY.\n"
        f"tauri.android.versionName={version}\n"
        f"tauri.android.versionCode={version_code}"
    )
    if not props_path.is_file() or props_path.read_text(encoding="utf-8") != props_content:
        atomic_write(props_path, props_content)

    assets_conf_path = gen_dir / "app" / "src" / "main" / "assets" / "tauri.conf.json"
    assets_conf_content = json.dumps(merged, separators=(",", ":"))
    if not assets_conf_path.is_file() or assets_conf_path.read_text(encoding="utf-8") != assets_conf_content:
        atomic_write(assets_conf_path, assets_conf_content)

    print(f"Wrote Android metadata: versionName={version} versionCode={version_code}")
    return 0


def cmd_merge_overlays(args: argparse.Namespace) -> int:
    _, override = load_merged_config(args.tauri_conf, args.android_conf, args.config or [])
    if override is not None:
        print(json.dumps(override, separators=(",", ":")))
    return 0


def copy_android_tree(src: Path, dst: Path) -> None:
    if dst.exists():
        shutil.rmtree(dst)
    shutil.copytree(
        src,
        dst,
        symlinks=False,
        ignore=shutil.ignore_patterns("build", ".gradle", ".cxx"),
    )


def unquote_groovy_string(expr: str) -> str | None:
    s = expr.strip()
    if len(s) >= 2 and s[0] == '"' and s[-1] == '"':
        # Decode Groovy/Rust {:?} double-quoted path literal.
        return json.loads(s)
    if len(s) >= 2 and s[0] == "'" and s[-1] == "'":
        return s[1:-1].replace("\\'", "'").replace("\\\\", "\\")
    return None


def groovy_quote(value: str) -> str:
    return json.dumps(value)


def cmd_relocate_plugins(args: argparse.Namespace) -> int:
    gen_dir = args.gen_dir.resolve()
    repo_root = args.repo_root.resolve()
    app_id: str = args.app_identifier
    pkg_rel = Path(*app_id.split("."))

    required_files = [
        gen_dir / "tauri.settings.gradle",
        gen_dir / "app" / "tauri.build.gradle.kts",
        gen_dir / "app" / "proguard-tauri.pro",
        gen_dir / "app" / "tauri.properties",
        gen_dir / "app" / "src" / "main" / "assets" / "tauri.conf.json",
        gen_dir / "app" / "src" / "main" / "java" / pkg_rel / "generated" / "RustWebView.kt",
        gen_dir / "app" / "src" / "main" / "java" / pkg_rel / "generated" / "WryActivity.kt",
        gen_dir / "app" / "src" / "main" / "java" / pkg_rel / "generated" / "TauriActivity.kt",
    ]
    missing = [str(p) for p in required_files if not p.is_file()]
    if missing:
        print("error: missing generated Android project file(s):\n  " + "\n  ".join(missing), file=sys.stderr)
        return 1

    settings_path = gen_dir / "tauri.settings.gradle"
    lines = settings_path.read_text(encoding="utf-8").splitlines()

    parsed: list[tuple[int, str, Path, str, str]] = []
    tauri_android_src: Path | None = None

    for idx, line in enumerate(lines):
        m = PROJECT_DIR_RE.match(line)
        if not m:
            continue
        name = m.group("name")
        arg = m.group("arg")
        raw_path = unquote_groovy_string(arg)
        if raw_path is None:
            # Already rewritten to new File(settingsDir, ...)
            continue
        src = Path(raw_path).resolve()
        if not src.is_dir():
            print(f"error: Android plugin '{name}' directory does not exist: {src}", file=sys.stderr)
            return 1
        parsed.append((idx, name, src, m.group("prefix"), m.group("suffix")))
        if name == "tauri-android":
            tauri_android_src = src

    if not parsed:
        # Either already relocated or empty; verify tauri-plugins exists if settingsDir is used.
        if "settingsDir" in settings_path.read_text(encoding="utf-8"):
            print(f"{settings_path}: plugins already relocated")
            return 0
        print(f"error: no plugin projectDir entries found in {settings_path}", file=sys.stderr)
        return 1

    if tauri_android_src is None:
        print(f"error: ':tauri-android' projectDir not found in {settings_path}", file=sys.stderr)
        return 1

    plugins_root = gen_dir / "tauri-plugins"
    if plugins_root.exists():
        shutil.rmtree(plugins_root)
    plugins_root.mkdir(parents=True, exist_ok=True)

    local_manifest: dict[str, str] = {}

    for idx, name, src, prefix, suffix in parsed:
        try:
            rel_to_repo = src.relative_to(repo_root)
            is_local = True
        except ValueError:
            rel_to_repo = None
            is_local = False

        if is_local and rel_to_repo is not None:
            rel_from_gen = Path(os.path.relpath(src, gen_dir)).as_posix()
            lines[idx] = f"{prefix}settingsDir, {groovy_quote(rel_from_gen)}){suffix}"
            # Preserve local plugin's .tauri/tauri-api (copied by tauri-plugin build.rs) so the
            # package runner can restore it without running Cargo.
            local_tauri_api = src / ".tauri" / "tauri-api"
            api_src = local_tauri_api if local_tauri_api.is_dir() else tauri_android_src
            copy_android_tree(api_src, plugins_root / "_local" / name / "tauri-api")
            local_manifest[name] = rel_to_repo.as_posix()
        else:
            dest = plugins_root / name
            copy_android_tree(src, dest)
            if name != "tauri-android":
                plugin_api = dest / ".tauri" / "tauri-api"
                if not plugin_api.is_dir():
                    copy_android_tree(tauri_android_src, plugin_api)
            rel_from_gen = f"tauri-plugins/{name}"
            lines[idx] = f"{prefix}settingsDir, {groovy_quote(rel_from_gen)}){suffix}"

    if local_manifest:
        atomic_write(
            plugins_root / "_local" / "manifest.json",
            json.dumps(local_manifest, indent=2, sort_keys=True) + "\n",
        )

    atomic_write(settings_path, "\n".join(lines) + "\n")
    print(f"Relocated {len(parsed)} Android Gradle subprojects into {plugins_root}")
    return 0


def cmd_restore_local_plugins(args: argparse.Namespace) -> int:
    gen_dir = args.gen_dir.resolve()
    repo_root = args.repo_root.resolve()
    manifest_path = gen_dir / "tauri-plugins" / "_local" / "manifest.json"
    if not manifest_path.is_file():
        return 0
    manifest: dict[str, str] = json.loads(manifest_path.read_text(encoding="utf-8"))
    for name, rel_plugin_dir in sorted(manifest.items()):
        src = gen_dir / "tauri-plugins" / "_local" / name / "tauri-api"
        if not src.is_dir():
            print(f"error: exported local plugin tauri-api missing: {src}", file=sys.stderr)
            return 1
        dst = repo_root / rel_plugin_dir / ".tauri" / "tauri-api"
        copy_android_tree(src, dst)
        print(f"Restored {dst}")
    return 0


# wry calls `WebView.setWebContentsDebuggingEnabled` over JNI only when it is built with
# `debug_assertions` or the `devtools` feature (`src/android/main_pipe.rs`), so the method name is
# present in the main library exactly when the app's WebView can be inspected over CDP.
WEBVIEW_DEBUGGING_MARKER = b"setWebContentsDebuggingEnabled"


def cmd_verify_package(args: argparse.Namespace) -> int:
    pkg_path: Path = args.path
    if not pkg_path.is_file():
        print(f"error: package not found: {pkg_path}", file=sys.stderr)
        return 1
    expected = sorted(a.strip() for a in args.expected_abis.split(",") if a.strip()) if args.expected_abis else []
    prefix = "base/lib/" if args.kind == "aab" else "lib/"
    lib_name = args.lib_name

    with zipfile.ZipFile(pkg_path) as zf:
        infos = [
            info
            for info in zf.infolist()
            if info.filename.startswith(prefix) and info.filename.endswith(".so")
        ]
        main_libs = {
            info.filename: zf.read(info.filename)
            for info in infos
            if info.filename.endswith(f"/lib{lib_name}.so")
        }

    abis_with_main: set[str] = set()
    all_abis: set[str] = set()
    uncompressed_libs: list[str] = []
    debuggable_libs: list[str] = []
    plain_libs: list[str] = []

    for info in infos:
        rest = info.filename[len(prefix) :]
        parts = rest.split("/")
        if len(parts) < 2:
            continue
        abi, fname = parts[0], parts[-1]
        all_abis.add(abi)
        if fname == f"lib{lib_name}.so":
            abis_with_main.add(abi)
            data = main_libs[info.filename]
            (debuggable_libs if WEBVIEW_DEBUGGING_MARKER in data else plain_libs).append(info.filename)
        if args.expect_compressed and info.compress_type != zipfile.ZIP_DEFLATED:
            uncompressed_libs.append(info.filename)

    if not abis_with_main:
        print(f"error: {pkg_path} contains no {prefix}<abi>/lib{lib_name}.so", file=sys.stderr)
        return 1

    if expected:
        found = sorted(abis_with_main)
        if found != expected:
            print(
                f"error: {pkg_path} ABIs mismatch: expected {expected}, found {found}",
                file=sys.stderr,
            )
            return 1

    if uncompressed_libs:
        print(
            f"error: {pkg_path} expected DEFLATE-compressed .so files, found uncompressed: {uncompressed_libs}",
            file=sys.stderr,
        )
        return 1

    if args.webview_debugging == "forbid" and debuggable_libs:
        print(
            f"error: {pkg_path} has WebView debugging compiled in (tauri/devtools or a debug build): "
            f"{debuggable_libs}; only BRULION_ANDROID_E2E=1 builds may carry it",
            file=sys.stderr,
        )
        return 1
    if args.webview_debugging == "require" and plain_libs:
        print(
            f"error: {pkg_path} lacks WebView debugging (setWebContentsDebuggingEnabled): {plain_libs}; "
            "an end-to-end build needs the tauri/devtools feature",
            file=sys.stderr,
        )
        return 1

    if args.print_abi_tag:
        sorted_all = sorted(all_abis)
        print(sorted_all[0] if len(sorted_all) == 1 else "tauri")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Helpers for staged Tauri v2 Android builds")
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("deps-hash")
    p.add_argument("--lock", type=Path, default=DEFAULT_LOCK)
    p.add_argument("--toolchain", type=Path, default=DEFAULT_TOOLCHAIN)
    p.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST)
    p.set_defaults(func=cmd_deps_hash)

    p = sub.add_parser("write-metadata")
    p.add_argument("--gen-dir", type=Path, default=DEFAULT_GEN_DIR)
    p.add_argument("--tauri-conf", type=Path, default=DEFAULT_TAURI_CONF)
    p.add_argument("--android-conf", type=Path, default=DEFAULT_ANDROID_CONF)
    p.add_argument("--config", action="append", default=[])
    p.set_defaults(func=cmd_write_metadata)

    p = sub.add_parser("merge-overlays")
    p.add_argument("--tauri-conf", type=Path, default=DEFAULT_TAURI_CONF)
    p.add_argument("--android-conf", type=Path, default=DEFAULT_ANDROID_CONF)
    p.add_argument("--config", action="append", default=[])
    p.set_defaults(func=cmd_merge_overlays)

    p = sub.add_parser("relocate-plugins")
    p.add_argument("--gen-dir", type=Path, default=DEFAULT_GEN_DIR)
    p.add_argument("--repo-root", type=Path, default=REPO_ROOT)
    p.add_argument("--app-identifier", required=True)
    p.set_defaults(func=cmd_relocate_plugins)

    p = sub.add_parser("restore-local-plugins")
    p.add_argument("--gen-dir", type=Path, default=DEFAULT_GEN_DIR)
    p.add_argument("--repo-root", type=Path, default=REPO_ROOT)
    p.set_defaults(func=cmd_restore_local_plugins)

    p = sub.add_parser("verify-package")
    p.add_argument("--kind", choices=("apk", "aab"), required=True)
    p.add_argument("--path", type=Path, required=True)
    p.add_argument("--expected-abis", default="")
    p.add_argument("--lib-name", default="brulion_lib")
    p.add_argument("--expect-compressed", action="store_true")
    p.add_argument("--print-abi-tag", action="store_true")
    p.add_argument("--webview-debugging", choices=("forbid", "require"), default="forbid")
    p.set_defaults(func=cmd_verify_package)

    args = parser.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
