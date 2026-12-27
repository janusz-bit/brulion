#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Checks 1:1 parity of all 272 non-`commands::rpc` host commands between
`src-tauri/src/lib.rs` (`tauri::generate_handler![...]`) and
`blood/packages/brulion_host/registry.blood` (`canonical_host_commands()`).
"""

import pathlib
import re
import sys

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]).resolve()
LIB_RS = ROOT / "src-tauri" / "src" / "lib.rs"
REGISTRY = ROOT / "blood" / "packages" / "brulion_host" / "registry.blood"


def extract_tauri_commands(path: pathlib.Path) -> list[tuple[str, str]]:
    src = path.read_text(encoding="utf-8")
    m = re.search(r"tauri::generate_handler!\[(.*?)\]", src, re.S)
    if not m:
        raise RuntimeError(f"Could not find tauri::generate_handler![...] in {path}")
    out: list[tuple[str, str]] = []
    for raw in m.group(1).splitlines():
        line = raw.strip().rstrip(",")
        if not line or line.startswith("//") or line.startswith("#"):
            continue
        mod, fn = line.split("::", 1)
        if mod == "commands" and fn == "rpc":
            continue
        out.append((fn, mod))
    return out


def extract_blood_commands(path: pathlib.Path) -> list[tuple[str, str, str]]:
    src = path.read_text(encoding="utf-8")
    return re.findall(r'hspec\("([^"]+)",\s*"([^"]+)",\s*(\.[A-Za-z0-9_]+)\)', src)


def main() -> int:
    tauri = extract_tauri_commands(LIB_RS)
    blood = extract_blood_commands(REGISTRY)

    tauri_names = [fn for fn, _ in tauri]
    blood_names = [fn for fn, _, _ in blood]

    errors: list[str] = []

    if len(tauri_names) != len(set(tauri_names)):
        errors.append("Duplicate command names in src-tauri/src/lib.rs")
    if len(blood_names) != len(set(blood_names)):
        errors.append("Duplicate command names in blood/packages/brulion_host/registry.blood")

    tauri_map = {fn: mod for fn, mod in tauri}
    blood_map = {fn: (mod, route) for fn, mod, route in blood}

    missing = sorted(set(tauri_map) - set(blood_map))
    extra = sorted(set(blood_map) - set(tauri_map))
    if missing:
        errors.append(f"Missing in Blood brulion_host/registry.blood ({len(missing)}): {missing[:10]}")
    if extra:
        errors.append(f"Extra in Blood brulion_host/registry.blood ({len(extra)}): {extra[:10]}")

    for fn in sorted(set(tauri_map) & set(blood_map)):
        tmod = tauri_map[fn]
        bmod, _ = blood_map[fn]
        if tmod != bmod:
            errors.append(f"Module mismatch for {fn}: Tauri={tmod}, Blood={bmod}")

    const_m = re.search(
        r"pub const CANONICAL_HOST_COMMAND_COUNT:\s*u64\s*=\s*(\d+)u64",
        REGISTRY.read_text(encoding="utf-8"),
    )
    if not const_m:
        errors.append("CANONICAL_HOST_COMMAND_COUNT constant not found in registry.blood")
    elif int(const_m.group(1)) != len(blood_names):
        errors.append(
            f"CANONICAL_HOST_COMMAND_COUNT ({const_m.group(1)}) != actual entries ({len(blood_names)})"
        )

    if errors:
        for err in errors:
            print(f"FAIL: {err}", file=sys.stderr)
        return 1

    routes: dict[str, int] = {}
    for _, _, r in blood:
        routes[r] = routes.get(r, 0) + 1
    print(
        f"PASS: brulion_host/registry.blood matches src-tauri/src/lib.rs 1:1 "
        f"({len(blood_names)} non-rpc host commands; routes={routes})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
