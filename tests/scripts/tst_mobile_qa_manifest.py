#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Verifies that tests/android/mobile-surface-manifest.json stays in 1:1 sync with Brulion's
actual frontend surface definitions:

  * web/src/rpc/protocol.generated.ts -> `export type DestinationKind` (every main view)
  * web/src/store/appStore.ts         -> `export type SettingsSectionId` (every Settings section)
  * web/src/shell/AppShell.tsx        -> every `overlay('<name>', ...)` and `renderLazyModal('<name>', ...)`

Also validates manifest schema invariants (valid domains, automation levels, seed artifact names,
non-empty optionMatrix dimensions, no duplicates) and runs self-tests proving the drift checks
fail on missing, stale, or malformed entries.

Zero external dependencies (Python 3 stdlib only).
Usage: python3 tests/scripts/tst_mobile_qa_manifest.py [repository root]
"""

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(
    sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2]
).resolve()

VALID_AUTOMATED = {"auto", "agent", "device-only"}

failed = 0


def expect(what: str, ok: object, detail: str = "") -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        suffix = f" ({detail})" if detail else ""
        print(f"FAIL!  : {what}{suffix}")
        failed += 1


def extract_ts_string_union(source: str, type_name: str) -> set[str]:
    """Extracts string literal members of `export type <type_name> = ...;`."""
    pattern = re.compile(
        rf"export\s+type\s+{re.escape(type_name)}\s*=\s*(.*?);",
        re.DOTALL,
    )
    match = pattern.search(source)
    if not match:
        return set()
    return set(re.findall(r"['\"]([A-Za-z0-9_-]+)['\"]", match.group(1)))


def extract_app_shell_overlays(source: str) -> set[str]:
    """Extracts literal names passed to `overlay('<name>', ...)` and `renderLazyModal('<name>', ...)`."""
    return set(
        re.findall(
            r"\b(?:overlay|renderLazyModal)\(\s*['\"]([A-Za-z0-9_-]+)['\"]",
            source,
        )
    )


def check_manifest(
    manifest: dict,
    *,
    source_destinations: set[str],
    source_settings: set[str],
    source_overlays: set[str],
) -> list[str]:
    """Returns a list of error strings; empty list means the manifest matches the source cleanly."""
    errors: list[str] = []

    domains = {d["id"] for d in manifest.get("domains", []) if isinstance(d, dict) and "id" in d}
    if not domains:
        errors.append("manifest has no domains")

    seed_artifacts = set(manifest.get("seedArtifacts", []))
    if not seed_artifacts:
        errors.append("manifest has no seedArtifacts")

    def check_bucket(
        bucket_name: str,
        expected_ids: set[str] | None,
        require_reach: bool = False,
    ) -> set[str]:
        items = manifest.get(bucket_name)
        if not isinstance(items, list) or not items:
            errors.append(f"manifest.{bucket_name} must be a non-empty list")
            return set()
        seen: set[str] = set()
        for idx, item in enumerate(items):
            if not isinstance(item, dict):
                errors.append(f"{bucket_name}[{idx}] must be an object")
                continue
            item_id = item.get("id")
            if not isinstance(item_id, str) or not item_id:
                errors.append(f"{bucket_name}[{idx}] missing string id")
                continue
            if item_id in seen:
                errors.append(f"{bucket_name}: duplicate id '{item_id}'")
            seen.add(item_id)

            domain = item.get("domain")
            if domain not in domains:
                errors.append(f"{bucket_name}.{item_id}: unknown domain '{domain}'")

            automated = item.get("automated")
            if automated not in VALID_AUTOMATED:
                errors.append(
                    f"{bucket_name}.{item_id}: automated='{automated}' not in {sorted(VALID_AUTOMATED)}"
                )

            by_platform = item.get("automatedByPlatform")
            if by_platform is not None:
                if not isinstance(by_platform, dict) or not by_platform:
                    errors.append(f"{bucket_name}.{item_id}: automatedByPlatform must be a non-empty object")
                else:
                    for plat, mode in by_platform.items():
                        if mode not in VALID_AUTOMATED:
                            errors.append(
                                f"{bucket_name}.{item_id}: automatedByPlatform.{plat}='{mode}' invalid"
                            )

            options = item.get("optionsToCheck")
            if not isinstance(options, list) or not options or not all(
                isinstance(o, str) and o.strip() for o in options
            ):
                errors.append(f"{bucket_name}.{item_id}: optionsToCheck must be a non-empty string list")

            if require_reach and not item.get("reach") and not item.get("howToReach"):
                errors.append(f"{bucket_name}.{item_id}: missing reach/howToReach")

            req_seed = item.get("requiresSeed", [])
            if not isinstance(req_seed, list):
                errors.append(f"{bucket_name}.{item_id}: requiresSeed must be a list")
            else:
                unknown_seeds = sorted(set(req_seed) - seed_artifacts)
                if unknown_seeds:
                    errors.append(
                        f"{bucket_name}.{item_id}: unknown seed artifacts {unknown_seeds}"
                    )

        if expected_ids is not None:
            missing = sorted(expected_ids - seen)
            stale = sorted(seen - expected_ids)
            if missing:
                errors.append(f"{bucket_name}: missing source IDs {missing}")
            if stale:
                errors.append(f"{bucket_name}: stale manifest IDs not in source {stale}")
        return seen

    dest_ids = check_bucket("destinations", source_destinations, require_reach=True)
    check_bucket("settingsSections", source_settings)
    check_bucket("overlays", source_overlays, require_reach=True)
    check_bucket("surfaces", None, require_reach=True)
    check_bucket("nativeAndroid", None, require_reach=True)
    if "nativeDesktop" in manifest:
        check_bucket("nativeDesktop", None, require_reach=True)

    def check_matrix(field_name: str, required: bool = True) -> None:
        matrix = manifest.get(field_name)
        if matrix is None and not required:
            return
        if not isinstance(matrix, dict):
            errors.append(f"manifest.{field_name} must be an object")
            return
        dims = matrix.get("dimensions")
        if not isinstance(dims, dict) or len(dims) < 2:
            errors.append(f"{field_name}.dimensions must define at least 2 option dimensions")
        else:
            for dim_name, values in dims.items():
                if not isinstance(values, list) or len(values) < 2:
                    errors.append(f"{field_name}.dimensions.{dim_name} must have >= 2 values")
                elif len({json.dumps(v, sort_keys=True) for v in values}) != len(values):
                    errors.append(f"{field_name}.dimensions.{dim_name} contains duplicate values")
        probes = matrix.get("probeDestinations", [])
        if not isinstance(probes, list) or not probes:
            errors.append(f"{field_name}.probeDestinations must be a non-empty list")
        else:
            bad_probes = sorted(set(probes) - dest_ids)
            if bad_probes:
                errors.append(f"{field_name}.probeDestinations has unknown destinations {bad_probes}")

    check_matrix("optionMatrix", required=True)
    check_matrix("desktopOptionMatrix", required=False)

    return errors


def run_self_tests() -> None:
    sample_ts = """
    export type DestinationKind = 'journal' | 'tasks' | 'settings';
    export type SettingsSectionId = 'appearance' | 'android';
    """
    sample_shell = """
    {overlay('palette', open, close, <A />)}
    {renderLazyModal('conflicts', open, close, <B />)}
    """
    expect(
        "self-test: extract_ts_string_union parses DestinationKind",
        extract_ts_string_union(sample_ts, "DestinationKind") == {"journal", "tasks", "settings"},
    )
    expect(
        "self-test: extract_ts_string_union parses SettingsSectionId",
        extract_ts_string_union(sample_ts, "SettingsSectionId") == {"appearance", "android"},
    )
    expect(
        "self-test: extract_app_shell_overlays parses overlay and renderLazyModal",
        extract_app_shell_overlays(sample_shell) == {"palette", "conflicts"},
    )

    good = {
        "domains": [{"id": "core", "title": "Core"}],
        "seedArtifacts": ["journal", "zażółć"],
        "optionMatrix": {
            "dimensions": {"theme": ["dark", "light"], "language": ["pl", "en"]},
            "probeDestinations": ["journal"],
        },
        "destinations": [
            {
                "id": "journal",
                "domain": "core",
                "automated": "auto",
                "reach": "pill",
                "requiresSeed": ["journal", "zażółć"],
                "optionsToCheck": ["Polish text ąćęłńóśźż"],
            }
        ],
        "settingsSections": [
            {
                "id": "android",
                "domain": "core",
                "automated": "auto",
                "optionsToCheck": ["permissions"],
            }
        ],
        "overlays": [
            {
                "id": "palette",
                "domain": "core",
                "automated": "auto",
                "howToReach": "overflow",
                "optionsToCheck": ["search"],
            }
        ],
        "surfaces": [
            {
                "id": "mobile-drawer",
                "domain": "core",
                "automated": "auto",
                "howToReach": "avatar",
                "optionsToCheck": ["open"],
            }
        ],
        "nativeAndroid": [
            {
                "id": "android-share-sheet",
                "domain": "core",
                "automated": "auto",
                "howToReach": "intent",
                "optionsToCheck": ["save"],
            }
        ],
    }

    expect(
        "self-test: valid manifest passes with zero errors",
        check_manifest(
            good,
            source_destinations={"journal"},
            source_settings={"android"},
            source_overlays={"palette"},
        )
        == [],
    )

    missing_dest_errs = check_manifest(
        good,
        source_destinations={"journal", "new_screen"},
        source_settings={"android"},
        source_overlays={"palette"},
    )
    expect(
        "self-test: catches newly added DestinationKind missing from manifest",
        any("missing source IDs ['new_screen']" in e for e in missing_dest_errs),
        str(missing_dest_errs),
    )

    missing_settings_errs = check_manifest(
        good,
        source_destinations={"journal"},
        source_settings={"android", "new_tab"},
        source_overlays={"palette"},
    )
    expect(
        "self-test: catches newly added SettingsSectionId missing from manifest",
        any("missing source IDs ['new_tab']" in e for e in missing_settings_errs),
        str(missing_settings_errs),
    )

    missing_overlay_errs = check_manifest(
        good,
        source_destinations={"journal"},
        source_settings={"android"},
        source_overlays={"palette", "new-modal"},
    )
    expect(
        "self-test: catches newly added AppShell overlay missing from manifest",
        any("missing source IDs ['new-modal']" in e for e in missing_overlay_errs),
        str(missing_overlay_errs),
    )

    stale_errs = check_manifest(
        good,
        source_destinations=set(),
        source_settings={"android"},
        source_overlays={"palette"},
    )
    expect(
        "self-test: catches stale manifest destination removed from source",
        any("stale manifest IDs not in source ['journal']" in e for e in stale_errs),
        str(stale_errs),
    )


def main() -> int:
    run_self_tests()

    manifest_path = ROOT / "tests/android/mobile-surface-manifest.json"
    protocol_path = ROOT / "web/src/rpc/protocol.generated.ts"
    store_path = ROOT / "web/src/store/appStore.ts"
    shell_path = ROOT / "web/src/shell/AppShell.tsx"

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    source_destinations = extract_ts_string_union(
        protocol_path.read_text(encoding="utf-8"), "DestinationKind"
    )
    source_settings = extract_ts_string_union(
        store_path.read_text(encoding="utf-8"), "SettingsSectionId"
    )
    source_overlays = extract_app_shell_overlays(shell_path.read_text(encoding="utf-8"))

    expect(
        f"parsed DestinationKind from protocol.generated.ts ({len(source_destinations)} views)",
        len(source_destinations) >= 15,
    )
    expect(
        f"parsed SettingsSectionId from appStore.ts ({len(source_settings)} sections)",
        len(source_settings) >= 15,
    )
    expect(
        f"parsed shell overlays from AppShell.tsx ({len(source_overlays)} overlays)",
        len(source_overlays) >= 15,
    )

    errors = check_manifest(
        manifest,
        source_destinations=source_destinations,
        source_settings=source_settings,
        source_overlays=source_overlays,
    )
    expect(
        "mobile-surface-manifest.json matches DestinationKind, SettingsSectionId, and AppShell overlays 1:1",
        not errors,
        "; ".join(errors),
    )

    if failed:
        print(f"\ntst_mobile_qa_manifest: {failed} check(s) FAILED", file=sys.stderr)
        return 1
    print(
        f"\ntst_mobile_qa_manifest: all checks passed "
        f"({len(source_destinations)} destinations, {len(source_settings)} settings sections, "
        f"{len(source_overlays)} overlays)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
