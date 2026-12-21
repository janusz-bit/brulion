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
VALID_MENU_KINDS = {"hover-toolbar", "dropdown", "popover", "context-menu", "sheet-menu"}
VALID_DISMISS_MODES = {"escape", "outside-click", "toggle", "back", "pointer-leave"}
VALID_PLATFORMS = {"desktop", "android"}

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


def extract_testids_from_text(text: str) -> set[str]:
    """Literal `data-testid`, template-prefix `data-testid`, literal `id` tokens, and the `testId` /
    `itemTestIdPrefix` props of the shared components (`Popover`, `Menu`, `Switch`, `Field`), which
    they render as `data-testid`."""
    found: set[str] = set()
    found.update(re.findall(r"data-testid\s*=\s*['\"]([A-Za-z0-9_-]+)['\"]", text))
    found.update(re.findall(r"\btestId\s*=\s*['\"]([A-Za-z0-9_-]+)['\"]", text))
    found.update(re.findall(r"\bitemTestIdPrefix\s*=\s*['\"]([A-Za-z0-9_-]+)['\"]", text))
    found.update(re.findall(r"data-testid\s*=\s*\{`([A-Za-z0-9_-]+)\$\{", text))
    found.update(re.findall(r"\b(?:id|const\s+[A-Z0-9_]+_ID)\s*=\s*['\"]([A-Za-z0-9_-]+)['\"]", text))
    found.update(re.findall(r"toolbarId\s*=\s*`([A-Za-z0-9_-]+)\$\{", text))
    return found


def extract_frontend_testids(web_src: pathlib.Path) -> set[str]:
    """Every test id `extract_testids_from_text` finds in the non-test TSX files of web/src."""
    found: set[str] = set()
    if not web_src.exists():
        return found
    for path in web_src.rglob("*.tsx"):
        if path.name.endswith(".test.tsx"):
            continue
        found.update(extract_testids_from_text(path.read_text(encoding="utf-8")))
    return found


def testid_matches_source(testid: str, source_testids: set[str]) -> bool:
    if testid in source_testids:
        return True
    if testid.endswith("*"):
        prefix = testid[:-1]
        return any(s == prefix or s.startswith(prefix) for s in source_testids)
    # Match concrete indexed testids like `image-toolbar-0` against prefix `image-toolbar-`
    m = re.match(r"^([A-Za-z0-9_-]+-)\d+$", testid)
    if m and m.group(1) in source_testids:
        return True
    return False


def check_manifest(
    manifest: dict,
    *,
    source_destinations: set[str],
    source_settings: set[str],
    source_overlays: set[str],
    source_testids: set[str] | None = None,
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
        is_menus: bool = False,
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

            if is_menus:
                kind = item.get("kind")
                if kind not in VALID_MENU_KINDS:
                    errors.append(
                        f"{bucket_name}.{item_id}: kind='{kind}' not in {sorted(VALID_MENU_KINDS)}"
                    )
                dismissible = item.get("dismissible")
                if (
                    not isinstance(dismissible, list)
                    or not dismissible
                    or not all(isinstance(m, str) and m in VALID_DISMISS_MODES for m in dismissible)
                ):
                    errors.append(
                        f"{bucket_name}.{item_id}: dismissible must be a non-empty subset of {sorted(VALID_DISMISS_MODES)}"
                    )
                platforms = item.get("platforms")
                if (
                    not isinstance(platforms, list)
                    or not platforms
                    or not all(isinstance(p, str) and p in VALID_PLATFORMS for p in platforms)
                ):
                    errors.append(
                        f"{bucket_name}.{item_id}: platforms must be a non-empty subset of {sorted(VALID_PLATFORMS)}"
                    )
                if source_testids is not None:
                    for key in ("testid", "triggerTestid"):
                        tid = item.get(key)
                        if isinstance(tid, str) and tid and not testid_matches_source(tid, source_testids):
                            errors.append(
                                f"{bucket_name}.{item_id}: {key}='{tid}' not found in web/src"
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
    check_bucket("menus", None, require_reach=True, is_menus=True)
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
        "domains": [{"id": "core", "title": "Core"}, {"id": "menus", "title": "Menus"}],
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
        "menus": [
            {
                "id": "block-context-menu",
                "domain": "menus",
                "kind": "context-menu",
                "automated": "auto",
                "platforms": ["desktop", "android"],
                "testid": "block-menu",
                "dismissible": ["escape", "outside-click"],
                "howToReach": "Click block-actions-* or long-press block row",
                "optionsToCheck": ["viewport flip", "no obscured items"],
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
            source_testids={"block-menu"},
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

    bad_menu = json.loads(json.dumps(good))
    bad_menu["menus"][0]["kind"] = "bogus-kind"
    bad_menu["menus"][0]["dismissible"] = []
    bad_menu["menus"][0]["testid"] = "missing-menu-testid"
    menu_errs = check_manifest(
        bad_menu,
        source_destinations={"journal"},
        source_settings={"android"},
        source_overlays={"palette"},
        source_testids={"block-menu"},
    )
    expect(
        "self-test: catches invalid menu kind, empty dismissible, and missing testid in web/src",
        any("kind='bogus-kind'" in e for e in menu_errs)
        and any("dismissible" in e for e in menu_errs)
        and any("testid='missing-menu-testid'" in e for e in menu_errs),
        str(menu_errs),
    )


    shared = extract_testids_from_text(
        '<Menu testId="pagetree-context-menu" itemTestIdPrefix="pagetree-ctx-" />\n'
        "<Switch testId='settings-zażółć' />\n"
        '<div data-testid="block-menu" data-title="x" />\n'
        "<Popover qaName=\"not-a-testid\" />\n"
    )
    expect(
        "self-test: reads shared components' testId and itemTestIdPrefix props as test ids",
        {"pagetree-context-menu", "pagetree-ctx-", "block-menu"} <= shared
        and "not-a-testid" not in shared
        and not any("zażółć" in t for t in shared),
        str(sorted(shared)),
    )


def main() -> int:
    run_self_tests()

    manifest_path = ROOT / "tests/android/mobile-surface-manifest.json"
    protocol_path = ROOT / "web/src/rpc/protocol.generated.ts"
    store_path = ROOT / "web/src/store/appStore.ts"
    shell_path = ROOT / "web/src/shell/AppShell.tsx"
    web_src_dir = ROOT / "web/src"

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    source_destinations = extract_ts_string_union(
        protocol_path.read_text(encoding="utf-8"), "DestinationKind"
    )
    source_settings = extract_ts_string_union(
        store_path.read_text(encoding="utf-8"), "SettingsSectionId"
    )
    source_overlays = extract_app_shell_overlays(shell_path.read_text(encoding="utf-8"))
    source_testids = extract_frontend_testids(web_src_dir)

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
    expect(
        f"parsed frontend data-testid/id inventory from web/src ({len(source_testids)} ids)",
        len(source_testids) >= 50,
    )

    errors = check_manifest(
        manifest,
        source_destinations=source_destinations,
        source_settings=source_settings,
        source_overlays=source_overlays,
        source_testids=source_testids,
    )
    expect(
        "mobile-surface-manifest.json matches DestinationKind, SettingsSectionId, AppShell overlays, and menu testids 1:1",
        not errors,
        "; ".join(errors),
    )

    menu_count = len(manifest.get("menus", []))
    expect(
        f"manifest defines hover/dropdown/popover/context menu surfaces ({menu_count} entries)",
        menu_count >= 15,
    )

    if failed:
        print(f"\ntst_mobile_qa_manifest: {failed} check(s) FAILED", file=sys.stderr)
        return 1
    print(
        f"\ntst_mobile_qa_manifest: all checks passed "
        f"({len(source_destinations)} destinations, {len(source_settings)} settings sections, "
        f"{len(source_overlays)} overlays, {menu_count} menus/popovers)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
