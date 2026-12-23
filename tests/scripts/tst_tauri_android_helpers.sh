#!/usr/bin/env bash
# tests/scripts/tst_tauri_android_helpers.sh: unit tests for scripts/tauri-android-helpers.py,
# scripts/tauri-android-build.sh flavor/Play guards, and .github/workflows/tauri-android.yml.
set -uo pipefail
script=${1:-scripts/tauri-android-helpers.py}
command -v python3 >/dev/null || { echo "SKIP   : no python3"; exit 77; }

python3 - "$script" <<'PY'
import importlib.util
import json
import pathlib
import sys
import tempfile
import zipfile

script_path = pathlib.Path(sys.argv[1])
spec = importlib.util.spec_from_file_location("tauri_android_helpers", script_path)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

failures = 0


def check(desc: str, cond: bool) -> None:
    global failures
    if cond:
        print(f"PASS   : {desc}")
    else:
        print(f"FAIL!  : {desc}")
        failures += 1


# 1. deps-hash ignores local package version bumps, but changes when external deps or profile change.
with tempfile.TemporaryDirectory() as td:
    root = pathlib.Path(td)
    toolchain = root / "rust-toolchain.toml"
    toolchain.write_text('[toolchain]\nchannel = "1.99.0"\n', encoding="utf-8")
    manifest = root / "Cargo.toml"
    manifest.write_text(
        '[package]\nname = "brulion"\nversion = "0.45.0"\n'
        '[lib]\nname = "brulion_lib"\ncrate-type = ["cdylib", "rlib"]\n'
        '[profile.release]\nlto = true\ncodegen-units = 1\nopt-level = "s"\n',
        encoding="utf-8",
    )
    lock_v1 = root / "Cargo1.lock"
    lock_v1.write_text(
        'version = 4\n\n'
        '[[package]]\nname = "brulion"\nversion = "0.45.0"\n\n'
        '[[package]]\nname = "brulion-core"\nversion = "0.45.0"\n\n'
        '[[package]]\nname = "serde"\nversion = "1.0.210"\n'
        'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
        'checksum = "aaa"\n',
        encoding="utf-8",
    )
    lock_v2 = root / "Cargo2.lock"
    lock_v2.write_text(
        lock_v1.read_text(encoding="utf-8").replace("0.45.0", "0.46.0"),
        encoding="utf-8",
    )
    lock_v3 = root / "Cargo3.lock"
    lock_v3.write_text(
        lock_v1.read_text(encoding="utf-8").replace("1.0.210", "1.0.211"),
        encoding="utf-8",
    )

    h1 = mod.compute_deps_hash(lock_v1, toolchain, manifest)
    h2 = mod.compute_deps_hash(lock_v2, toolchain, manifest)
    h3 = mod.compute_deps_hash(lock_v3, toolchain, manifest)
    check("deps-hash stable across local brulion version bumps", h1 == h2 and len(h1) == 64)
    check("deps-hash changes when an external crate version changes", h1 != h3)

    manifest.write_text(
        manifest.read_text(encoding="utf-8").replace("lto = true", 'lto = "thin"'),
        encoding="utf-8",
    )
    h4 = mod.compute_deps_hash(lock_v1, toolchain, manifest)
    check("deps-hash changes when [profile.release] changes", h1 != h4)

# 2. write-metadata merges tauri.conf.json + tauri.android.conf.json + --config overlays and computes versionCode.
with tempfile.TemporaryDirectory() as td:
    root = pathlib.Path(td)
    gen = root / "gen" / "android"
    tauri_conf = root / "tauri.conf.json"
    android_conf = root / "tauri.android.conf.json"
    tauri_conf.write_text(
        json.dumps({
            "version": "0.45.2",
            "identifier": "io.github.januszbit.brulion",
            "bundle": {"icon": ["a.png", "b.png"], "android": {"minSdkVersion": 24}},
        }),
        encoding="utf-8",
    )
    android_conf.write_text(
        json.dumps({"bundle": {"icon": ["icons/32x32.png"]}}),
        encoding="utf-8",
    )
    rc = mod.main([
        "write-metadata",
        "--gen-dir", str(gen),
        "--tauri-conf", str(tauri_conf),
        "--android-conf", str(android_conf),
        "--config", '{"productName":"Brulion Test"}',
    ])
    check("write-metadata exits 0", rc == 0)
    props = (gen / "app" / "tauri.properties").read_text(encoding="utf-8")
    check("tauri.properties has versionName=0.45.2", "tauri.android.versionName=0.45.2" in props)
    lines = props.splitlines()
    check("tauri.properties: the default versionCode is the universal one (450020)", "tauri.android.versionCode=450020" in lines)
    check(
        "tauri.properties: a versionCode per ABI flavor of the Gradle project",
        [line for line in lines if line.startswith("brulion.android.versionCode.")] == [
            "brulion.android.versionCode.arm=450021",
            "brulion.android.versionCode.arm64=450022",
            "brulion.android.versionCode.x86=450023",
            "brulion.android.versionCode.x86_64=450024",
        ],
    )
    check("tauri.properties ends without a newline, as the Tauri CLI writes it", not props.endswith("\n"))
    merged = json.loads((gen / "app" / "src" / "main" / "assets" / "tauri.conf.json").read_text(encoding="utf-8"))
    check("merged tauri.conf.json applied android overlay", merged["bundle"]["icon"] == ["icons/32x32.png"])
    check("merged tauri.conf.json preserved minSdkVersion", merged["bundle"]["android"]["minSdkVersion"] == 24)
    check("merged tauri.conf.json applied --config overlay", merged["productName"] == "Brulion Test")

# 3. relocate-plugins and restore-local-plugins make tauri.settings.gradle portable.
with tempfile.TemporaryDirectory() as td:
    base = pathlib.Path(td)
    repo = base / "repo"
    cargo_reg = base / "cargo-reg"
    gen = repo / "src-tauri" / "gen" / "android"
    local_plugin = repo / "src-tauri" / "plugins" / "brulion-android" / "android"
    tauri_android = cargo_reg / "tauri-2.12.7" / "mobile" / "android"
    ext_plugin = cargo_reg / "tauri-plugin-fs-2.7.1" / "android"

    for d in (
        gen / "app" / "src" / "main" / "assets",
        gen / "app" / "src" / "main" / "java" / "io" / "github" / "januszbit" / "brulion" / "generated",
        local_plugin / "src",
        tauri_android / "src",
        tauri_android / "build" / "should-skip",
        ext_plugin / "src",
    ):
        d.mkdir(parents=True, exist_ok=True)

    (tauri_android / "src" / "Tauri.kt").write_text("// tauri\n", encoding="utf-8")
    (tauri_android / "build" / "should-skip" / "junk.txt").write_text("junk", encoding="utf-8")
    (ext_plugin / "src" / "FsPlugin.kt").write_text("// fs\n", encoding="utf-8")
    (local_plugin / "src" / "BrulionPlugin.kt").write_text("// local\n", encoding="utf-8")

    (gen / "app" / "tauri.build.gradle.kts").write_text("// deps\n", encoding="utf-8")
    (gen / "app" / "proguard-tauri.pro").write_text("# proguard\n", encoding="utf-8")
    (gen / "app" / "tauri.properties").write_text("tauri.android.versionCode=45000\n", encoding="utf-8")
    (gen / "app" / "src" / "main" / "assets" / "tauri.conf.json").write_text("{}", encoding="utf-8")
    (gen / "app" / "src" / "main" / "java" / "io" / "github" / "januszbit" / "brulion" / "generated" / "RustWebView.kt").write_text("// rwv\n", encoding="utf-8")
    (gen / "app" / "src" / "main" / "java" / "io" / "github" / "januszbit" / "brulion" / "generated" / "WryActivity.kt").write_text("// wa\n", encoding="utf-8")
    (gen / "app" / "src" / "main" / "java" / "io" / "github" / "januszbit" / "brulion" / "generated" / "TauriActivity.kt").write_text("// ta\n", encoding="utf-8")
    (gen / "tauri.settings.gradle").write_text(
        "// THIS IS AN AUTOGENERATED FILE. DO NOT EDIT THIS FILE DIRECTLY.\n"
        "include ':tauri-android'\n"
        f'project(\':tauri-android\').projectDir = new File("{tauri_android}")\n'
        "include ':tauri-plugin-brulion-android'\n"
        f'project(\':tauri-plugin-brulion-android\').projectDir = new File("{local_plugin}")\n'
        "include ':tauri-plugin-fs'\n"
        f'project(\':tauri-plugin-fs\').projectDir = new File("{ext_plugin}")\n',
        encoding="utf-8",
    )

    rc = mod.main([
        "relocate-plugins",
        "--gen-dir", str(gen),
        "--repo-root", str(repo),
        "--app-identifier", "io.github.januszbit.brulion",
    ])
    check("relocate-plugins exits 0", rc == 0)
    rewritten = (gen / "tauri.settings.gradle").read_text(encoding="utf-8")
    check("tauri-android rewritten to settingsDir/tauri-plugins", 'new File(settingsDir, "tauri-plugins/tauri-android")' in rewritten)
    check("external plugin rewritten to settingsDir/tauri-plugins", 'new File(settingsDir, "tauri-plugins/tauri-plugin-fs")' in rewritten)
    check("local plugin rewritten to relative path", 'new File(settingsDir, "../../plugins/brulion-android/android")' in rewritten)
    check("external plugin got missing .tauri/tauri-api", (gen / "tauri-plugins" / "tauri-plugin-fs" / ".tauri" / "tauri-api" / "src" / "Tauri.kt").is_file())
    check("build/ directory excluded from vendored plugins", not (gen / "tauri-plugins" / "tauri-android" / "build").exists())
    check("relocate-plugins is idempotent", mod.main([
        "relocate-plugins", "--gen-dir", str(gen), "--repo-root", str(repo), "--app-identifier", "io.github.januszbit.brulion"
    ]) == 0)

    # Simulate fresh package runner checkout without .tauri/tauri-api in local plugin.
    rc = mod.main(["restore-local-plugins", "--gen-dir", str(gen), "--repo-root", str(repo)])
    check("restore-local-plugins exits 0", rc == 0)
    check("local plugin .tauri/tauri-api restored", (local_plugin / ".tauri" / "tauri-api" / "src" / "Tauri.kt").is_file())

# 4. verify-package checks ABIs and compression on APK and AAB.
with tempfile.TemporaryDirectory() as td:
    root = pathlib.Path(td)
    apk_ok = root / "ok.apk"
    with zipfile.ZipFile(apk_ok, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("lib/arm64-v8a/libbrulion_lib.so", b"ELF" * 100)
    apk_stored = root / "stored.apk"
    with zipfile.ZipFile(apk_stored, "w", compression=zipfile.ZIP_STORED) as zf:
        zf.writestr("lib/arm64-v8a/libbrulion_lib.so", b"ELF" * 100)
    aab_ok = root / "ok.aab"
    with zipfile.ZipFile(aab_ok, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for abi in ("arm64-v8a", "armeabi-v7a", "x86", "x86_64"):
            zf.writestr(f"base/lib/{abi}/libbrulion_lib.so", b"ELF" * 10)

    check("verify-package accepts compressed arm64-v8a APK", mod.main([
        "verify-package", "--kind", "apk", "--path", str(apk_ok), "--expected-abis", "arm64-v8a", "--expect-compressed"
    ]) == 0)
    check("verify-package rejects uncompressed APK when --expect-compressed", mod.main([
        "verify-package", "--kind", "apk", "--path", str(apk_stored), "--expected-abis", "arm64-v8a", "--expect-compressed"
    ]) != 0)
    check("verify-package accepts 4-ABI AAB", mod.main([
        "verify-package", "--kind", "aab", "--path", str(aab_ok), "--expected-abis", "arm64-v8a,armeabi-v7a,x86,x86_64"
    ]) == 0)
    check("verify-package rejects AAB missing an ABI", mod.main([
        "verify-package", "--kind", "aab", "--path", str(aab_ok), "--expected-abis", "arm64-v8a"
    ]) != 0)

# 5. verify-package forbids WebView debugging by default (release) and requires it on request (E2E).
with tempfile.TemporaryDirectory() as td:
    root = pathlib.Path(td)
    plain = root / "plain.apk"
    with zipfile.ZipFile(plain, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("lib/x86_64/libbrulion_lib.so", b"ELF" * 100)
    debuggable = root / "debuggable.apk"
    with zipfile.ZipFile(debuggable, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("lib/x86_64/libbrulion_lib.so", b"ELF" + b"setWebContentsDebuggingEnabled" + b"ELF")
        zf.writestr("lib/x86_64/libc++_shared.so", b"ELF")

    check("verify-package accepts a release APK without WebView debugging", mod.main([
        "verify-package", "--kind", "apk", "--path", str(plain)
    ]) == 0)
    check("verify-package rejects WebView debugging in a release APK (default)", mod.main([
        "verify-package", "--kind", "apk", "--path", str(debuggable)
    ]) != 0)
    check("verify-package rejects WebView debugging with --webview-debugging forbid", mod.main([
        "verify-package", "--kind", "apk", "--path", str(debuggable), "--webview-debugging", "forbid"
    ]) != 0)
    check("verify-package accepts an E2E APK with WebView debugging", mod.main([
        "verify-package", "--kind", "apk", "--path", str(debuggable), "--webview-debugging", "require"
    ]) == 0)
    check("verify-package rejects an E2E APK without WebView debugging", mod.main([
        "verify-package", "--kind", "apk", "--path", str(plain), "--webview-debugging", "require"
    ]) != 0)

# 6. versionCode: (major*1000000 + minor*1000 + patch) * 10 + the ABI's digit — one per ABI, every
#    one above the codes of the releases before (one code for all ABIs, 48000 for 0.48.0).
ABIS = ("universal", "armeabi-v7a", "arm64-v8a", "x86", "x86_64")


def raises(call) -> bool:
    try:
        call()
    except ValueError:
        return True
    return False


codes = {abi: mod.version_code("0.48.1", abi) for abi in ABIS}
check(
    f"0.48.1: universal/aab 480010, armeabi-v7a 480011, arm64-v8a 480012, x86 480013, x86_64 480014 ({codes})",
    codes == {"universal": 480010, "armeabi-v7a": 480011, "arm64-v8a": 480012, "x86": 480013, "x86_64": 480014},
)
check("the default ABI is the universal package (the .aab, a multi-ABI APK)", mod.version_code("0.48.1") == 480010)
check("the code all ABIs shared up to 0.48.0 is still known (48000)", mod.shared_version_code("0.48.0") == 48000)
check("a pre-release has its version's codes", mod.version_code("1.2.3-rc.1", "arm64-v8a") == 10020032)
check(
    "64-bit over 32-bit on one device: arm64-v8a above armeabi-v7a, x86_64 above x86",
    codes["arm64-v8a"] > codes["armeabi-v7a"] and codes["x86_64"] > codes["x86"],
)

# The upgrade path: whatever is installed — a release up to 0.48.0 (any ABI, the .aab: one shared
# code), or any ABI of a later version — every package of every later version has a higher code.
history = ["0.1.0", "0.8.1", "0.9.0", "0.47.0", "0.48.0"]
future = ["0.48.1", "0.48.2", "0.48.999", "0.49.0", "0.999.999", "1.0.0", "1.0.1", "2.0.0", "209.999.999"]
installed_before = max(mod.shared_version_code(v) for v in history)
check(
    "the first versions with per-ABI codes update every install of 0.48.0 (48000)",
    installed_before == 48000 and all(mod.version_code(v, abi) > installed_before for v in future for abi in ABIS),
)
check(
    "a build of 0.48.0 itself from this tree updates the released 0.48.0",
    all(mod.version_code("0.48.0", abi) > 48000 for abi in ABIS),
)
check(
    "every ABI of a version is above every ABI of the version before it",
    all(
        min(mod.version_code(new, abi) for abi in ABIS) > max(mod.version_code(old, abi) for abi in ABIS)
        for old, new in zip(future, future[1:])
    ),
)
all_codes = [mod.version_code(v, abi) for v in ["0.48.0"] + future for abi in ABIS]
check("no two packages share a code", len(set(all_codes)) == len(all_codes))
check("the highest code fits Android's limit (2100000000)", max(all_codes) == 2099999994)
check(
    "a version whose codes pass the limit is refused",
    raises(lambda: mod.version_code("210.0.0", "arm64-v8a")) and raises(lambda: mod.version_code("211.0.0")),
)
check("minor 1000 is refused (it would take the next major's codes)", raises(lambda: mod.version_code("0.1000.0")))
check("patch 1000 is refused (it would take the next minor's codes)", raises(lambda: mod.version_code("0.48.1000")))
check("an unknown ABI is refused", raises(lambda: mod.version_code("0.48.1", "mips")))
check("a version that is not X.Y.Z is refused", raises(lambda: mod.version_code("0.48")))
check("0.0.0 has no code for the universal package (a versionCode starts at 1)", raises(lambda: mod.version_code("0.0.0")))

explicit = {"version": "0.48.1", "bundle": {"android": {"versionCode": 7}}}
check(
    "an explicit bundle.android.versionCode is taken as it is, for every ABI",
    all(mod.compute_version_code(explicit, abi) == 7 for abi in ABIS),
)
check(
    "compute_version_code derives the ABI's code from the config's version",
    mod.compute_version_code({"version": "0.48.1"}, "armeabi-v7a") == 480011
    and mod.compute_version_code({"version": "0.48.1"}) == 480010,
)

# 7. The version-code subcommand (scripts/tauri-android-build.sh, scripts/fdroid-repo.sh).
import contextlib
import io
import subprocess


def run_main(*argv: str) -> tuple[int, str]:
    out = io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(io.StringIO()):
        try:
            rc = mod.main(list(argv))
        except SystemExit as stop:
            rc = stop.code
    return rc, out.getvalue().strip()


check("version-code --version 0.48.1 --abi arm64-v8a prints 480012", run_main("version-code", "--version", "0.48.1", "--abi", "arm64-v8a") == (0, "480012"))
check("version-code --version 0.48.1 prints the universal 480010", run_main("version-code", "--version", "0.48.1") == (0, "480010"))
check("version-code refuses an unknown ABI", run_main("version-code", "--version", "0.48.1", "--abi", "mips")[0] not in (0, None))
check("version-code refuses a malformed version", run_main("version-code", "--version", "v0.48")[0] not in (0, None))
with tempfile.TemporaryDirectory() as td:
    conf = pathlib.Path(td) / "tauri.conf.json"
    conf.write_text(json.dumps({"version": "0.49.0"}), encoding="utf-8")
    none = str(pathlib.Path(td) / "none.json")
    check(
        "version-code without --version reads the Tauri config (and its --config overlays)",
        run_main("version-code", "--tauri-conf", str(conf), "--android-conf", none, "--abi", "x86_64") == (0, "490004")
        and run_main(
            "version-code", "--tauri-conf", str(conf), "--android-conf", none, "--config", '{"version":"1.0.0"}'
        ) == (0, "10000000"),
    )

# 8. apk-version-code reads the versionCode of a package's binary manifest (the fixture APKs of
#    tests/scripts/fdroid-fixture-apk.py are what `fdroid update` and apksigner read too).
fixture = script_path.resolve().parent.parent / "tests" / "scripts" / "fdroid-fixture-apk.py"
with tempfile.TemporaryDirectory() as td:
    root = pathlib.Path(td)
    read = {}
    for code in (1, 48000, 480012, 2099999994):
        apk = root / f"{code}.apk"
        subprocess.run(
            [sys.executable, "-I", str(fixture), str(apk), "io.github.januszbit.brulion", str(code), "0.48.1", "arm64-v8a"],
            check=True,
        )
        read[code] = mod.apk_version_code(apk)
    check(f"apk_version_code reads what the manifest says ({read})", all(code == got for code, got in read.items()))
    check("apk-version-code prints it", run_main("apk-version-code", str(root / "480012.apk")) == (0, "480012"))
    no_manifest = root / "empty.apk"
    with zipfile.ZipFile(no_manifest, "w") as zf:
        zf.writestr("lib/arm64-v8a/libbrulion_lib.so", b"ELF")
    check("a package without AndroidManifest.xml is refused", raises(lambda: mod.apk_version_code(no_manifest)))
    text_manifest = root / "text.apk"
    with zipfile.ZipFile(text_manifest, "w") as zf:
        zf.writestr("AndroidManifest.xml", '<manifest android:versionCode="5"/>')
    check("a manifest that is not binary XML is refused", raises(lambda: mod.apk_version_code(text_manifest)))
    cut = root / "cut.apk"
    with zipfile.ZipFile(root / "480012.apk") as zf:
        manifest = zf.read("AndroidManifest.xml")
    with zipfile.ZipFile(cut, "w") as zf:
        zf.writestr("AndroidManifest.xml", manifest[: len(manifest) // 3])
    check("a truncated manifest is refused, not misread", raises(lambda: mod.apk_version_code(cut)))
    not_zip = root / "plain.apk"
    not_zip.write_text("zażółć gęślą jaźń\n", encoding="utf-8")
    check("a file that is no package is refused", raises(lambda: mod.apk_version_code(not_zip)))
    check("apk-version-code fails on it", run_main("apk-version-code", str(not_zip))[0] not in (0, None))

    # apk-codes: scripts/fdroid-repo.sh's reading of the APKs it publishes — per APK its versionCode,
    # version, ABI and the two names the version's changelog can have (the universal versionCode;
    # up to 0.48.0 the code all ABIs shared).
    def fixture_apk(name: str, code: int, abi: str) -> str:
        folder = root / str(code)
        folder.mkdir(exist_ok=True)
        subprocess.run(
            [sys.executable, "-I", str(fixture), str(folder / name), "io.github.januszbit.brulion", str(code), "1.0.0", abi],
            check=True,
        )
        return str(folder / name)

    own64 = fixture_apk("brulion-0.48.1-arm64-v8a.apk", 480012, "arm64-v8a")
    own32 = fixture_apk("brulion-0.48.1-armeabi-v7a.apk", 480011, "armeabi-v7a")
    old64 = fixture_apk("brulion-0.48.0-arm64-v8a.apk", 48000, "arm64-v8a")
    old32 = fixture_apk("brulion-0.48.0-armeabi-v7a.apk", 48000, "armeabi-v7a")
    emulator = fixture_apk("brulion-1.2.3-x86_64.apk", 10020034, "x86_64")
    rc, out = run_main("apk-codes", own64, own32, old64, old32, emulator)
    check(
        "apk-codes: versionCode, version, ABI, the universal code and the shared code of each APK",
        rc == 0
        and out.splitlines() == [
            "480012 0.48.1 arm64-v8a 480010 48001",
            "480011 0.48.1 armeabi-v7a 480010 48001",
            "48000 0.48.0 arm64-v8a 480000 48000",
            "48000 0.48.0 armeabi-v7a 480000 48000",
            "10020034 1.2.3 x86_64 10020030 1002003",
        ],
    )

    def refused(path: str, text: str) -> bool:
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            rc = mod.main(["apk-codes", own64, path])
        return rc != 0 and text in err.getvalue()

    check(
        "apk-codes refuses an APK whose versionCode is another ABI's",
        refused(
            fixture_apk("brulion-0.48.1-armeabi-v7a.apk", 480012, "armeabi-v7a"),
            "brulion-0.48.1-armeabi-v7a.apk has the versionCode 480012, its name says 480011 (or 48001, the one code of",
        ),
    )
    check(
        "apk-codes refuses an APK whose versionCode is another version's",
        refused(fixture_apk("brulion-0.48.1-arm64-v8a.apk", 48000, "arm64-v8a"), "has the versionCode 48000, its name says 480012"),
    )
    for name in ("brulion-debug.apk", "brulion-0.48.1-tauri.apk", "brulion-0.48.1-arm64-v8a-e2e.apk", "brulion-0.48-arm64-v8a.apk", "brulion-0.48.1-mips.apk"):
        check(f"apk-codes refuses the name {name}", refused(fixture_apk(name, 480012, "arm64-v8a"), f"unexpected APK name {name}"))
    plain = root / "brulion-0.48.1-arm64-v8a.apk"
    plain.write_text("zażółć gęślą jaźń\n", encoding="utf-8")
    check("apk-codes refuses a file that is no package", refused(str(plain), "no APK with an AndroidManifest.xml"))

# 9. patch-version-codes: the generated app/build.gradle.kts gives each ABI flavor its versionCode
#    from tauri.properties.
GRADLE = """import java.util.Properties

plugins {
    id("com.android.application")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

android {
    compileSdk = 36
    defaultConfig {
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
}

apply(from = file("tauri.build.gradle.kts"))
"""
with tempfile.TemporaryDirectory() as td:
    gradle = pathlib.Path(td) / "build.gradle.kts"
    gradle.write_text(GRADLE, encoding="utf-8")
    check("patch-version-codes exits 0", mod.main(["patch-version-codes", "--gradle", str(gradle)]) == 0)
    patched = gradle.read_text(encoding="utf-8")
    check("the template's own text is kept, the block comes after it", patched.startswith(GRADLE) and len(patched) > len(GRADLE))
    check("the block is marked", "// >>> brulion-abi-version-codes" in patched and "// <<< brulion-abi-version-codes" in patched)
    check(
        "every product flavor reads its key of tauri.properties",
        "productFlavors.configureEach" in patched
        and 'brulionVersionCodes["brulion.android.versionCode.$name"]' in patched
        and 'file("tauri.properties")' in patched,
    )
    check(
        "the block needs no import and no name of the template (java.util.* does not resolve in a Gradle Kotlin script)",
        "java.util" not in patched[len(GRADLE):] and "tauriProperties" not in patched[len(GRADLE):],
    )
    check("braces and parentheses balance", patched.count("{") == patched.count("}") and patched.count("(") == patched.count(")"))
    check("patch-version-codes is idempotent", mod.main(["patch-version-codes", "--gradle", str(gradle)]) == 0 and gradle.read_text(encoding="utf-8") == patched)
    crlf = pathlib.Path(td) / "crlf.gradle.kts"
    crlf.write_bytes(GRADLE.replace("\n", "\r\n").encode("utf-8"))
    mod.main(["patch-version-codes", "--gradle", str(crlf)])
    data = crlf.read_bytes()
    check("a file with CRLF line endings keeps them", b"brulion-abi-version-codes" in data and data.count(b"\r\n") == data.count(b"\n"))
    older = pathlib.Path(td) / "older.gradle.kts"
    older.write_text(
        GRADLE
        + "\n// >>> brulion-abi-version-codes: an earlier block\nandroid {\n    // zażółć\n}\n// <<< brulion-abi-version-codes\n"
        + "// after\n",
        encoding="utf-8",
    )
    mod.main(["patch-version-codes", "--gradle", str(older)])
    check(
        "a block of an earlier version of the script is replaced by today's, the rest kept",
        older.read_text(encoding="utf-8") == patched + "// after\n",
    )
    half = pathlib.Path(td) / "half.gradle.kts"
    half.write_text(GRADLE + "// >>> brulion-abi-version-codes\n", encoding="utf-8")
    check("a half-patched file (a marker without its end) is refused", mod.main(["patch-version-codes", "--gradle", str(half)]) != 0)
    check("a missing file is refused", mod.main(["patch-version-codes", "--gradle", str(pathlib.Path(td) / "none.kts")]) != 0)

# 9b. patch-main-activity: the page of the generated app's activity outlives a change of the font
#     size and of the display size.
MANIFEST = """<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application android:label="Zażółć">
        <activity
            android:configChanges="orientation|uiMode"
            android:launchMode="singleTask"
            android:name=".MainActivity">
        </activity>
        <activity android:name=".Other" android:configChanges="locale" />
    </application>
</manifest>
"""
with tempfile.TemporaryDirectory() as td:
    manifest = pathlib.Path(td) / "AndroidManifest.xml"

    def patch_activity(text):
        manifest.write_bytes(text.encode("utf-8"))
        code = mod.main(["patch-main-activity", "--manifest", str(manifest)])
        return code, manifest.read_bytes().decode("utf-8")

    wanted = MANIFEST.replace("orientation|uiMode", "orientation|uiMode|fontScale|density")
    check("patch-main-activity adds the font and display size to MainActivity and nothing else", patch_activity(MANIFEST) == (0, wanted))
    check("patch-main-activity is idempotent", patch_activity(wanted) == (0, wanted))
    crlf = MANIFEST.replace("\n", "\r\n")
    check("patch-main-activity keeps CRLF line endings", patch_activity(crlf) == (0, wanted.replace("\n", "\r\n")))
    for what, text in (
        ("without a MainActivity", MANIFEST.replace(".MainActivity", ".Main")),
        ("whose MainActivity has no configChanges", MANIFEST.replace('android:configChanges="orientation|uiMode"', "")),
    ):
        code, after = patch_activity(text)
        check(f"a manifest {what} is refused and left alone", code != 0 and after == text)
    check("patch-main-activity refuses a missing manifest", mod.main(["patch-main-activity", "--manifest", str(pathlib.Path(td) / "none.xml")]) != 0)

# 10. Flavor config resolution in scripts/tauri-android-build.sh (Play .play + "Brulion" defaults,
#     side-by-side .dev + "Brulion Dev", plain build, and input validation).
import os
import struct
import xml.etree.ElementTree as ET

repo_root = script_path.resolve().parent.parent
build_script = repo_root / "scripts" / "tauri-android-build.sh"
signing_script = repo_root / "scripts" / "tauri-android-signing.py"
workflow_path = repo_root / ".github" / "workflows" / "tauri-android.yml"


def run_build_fn(
    bash_body: str,
    args: list[str] | None = None,
    env_extra: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    for var in (
        "BRULION_ANDROID_PLAY",
        "BRULION_ANDROID_ID_SUFFIX",
        "BRULION_ANDROID_LABEL",
        "BRULION_ANDROID_E2E",
        "BRULION_ANDROID_AAB",
        "BRULION_UPDATE_CHECK",
        "GITHUB_ACTIONS",
        "ANDROID_HOME",
        "ANDROID_SDK_ROOT",
    ):
        env.pop(var, None)
    if env_extra:
        env.update(env_extra)
    return subprocess.run(
        ["bash", "-euo", "pipefail", "-c", f'source "$1"; shift\n{bash_body}', "_", str(build_script), *(args or [])],
        env=env,
        cwd=str(repo_root),
        text=True,
        capture_output=True,
    )


def resolve_flavor(env_extra: dict[str, str] | None = None) -> tuple[int, dict[str, str], str]:
    res = run_build_fn(
        'APP_IDENTIFIER="io.github.januszbit.brulion"\n'
        'APP_PRODUCT_NAME="Brulion"\n'
        'resolve_flavor_config\n'
        'printf "PLAY_MODE=%s\\nEFFECTIVE_ID_SUFFIX=%s\\nEFFECTIVE_LABEL=%s\\nEXPECTED_PACKAGE_ID=%s\\n" '
        '"$PLAY_MODE" "$EFFECTIVE_ID_SUFFIX" "$EFFECTIVE_LABEL" "$EXPECTED_PACKAGE_ID"\n',
        env_extra=env_extra,
    )
    parsed: dict[str, str] = {}
    if res.returncode == 0:
        for line in res.stdout.splitlines():
            k, _, v = line.partition("=")
            parsed[k] = v
    return res.returncode, parsed, res.stderr


rc, vals, _ = resolve_flavor({"BRULION_ANDROID_PLAY": "1"})
check(
    "BRULION_ANDROID_PLAY=1 defaults to .play suffix, Brulion label, and io.github.januszbit.brulion.play",
    rc == 0
    and vals == {
        "PLAY_MODE": "1",
        "EFFECTIVE_ID_SUFFIX": ".play",
        "EFFECTIVE_LABEL": "Brulion",
        "EXPECTED_PACKAGE_ID": "io.github.januszbit.brulion.play",
    },
)
rc, vals, _ = resolve_flavor({"BRULION_ANDROID_PLAY": "1", "BRULION_ANDROID_ID_SUFFIX": ".play", "BRULION_ANDROID_LABEL": "Brulion"})
check(
    "BRULION_ANDROID_PLAY=1 accepts explicit .play suffix and Brulion label",
    rc == 0 and vals.get("EXPECTED_PACKAGE_ID") == "io.github.januszbit.brulion.play" and vals.get("EFFECTIVE_LABEL") == "Brulion",
)
rc, _, err = resolve_flavor({"BRULION_ANDROID_PLAY": "1", "BRULION_ANDROID_ID_SUFFIX": ".dev"})
check("BRULION_ANDROID_PLAY=1 refuses non-.play BRULION_ANDROID_ID_SUFFIX", rc != 0 and ".play" in err)
rc, vals, _ = resolve_flavor({"BRULION_ANDROID_ID_SUFFIX": ".dev"})
check(
    "non-Play BRULION_ANDROID_ID_SUFFIX=.dev defaults label to Brulion Dev",
    rc == 0
    and vals == {
        "PLAY_MODE": "0",
        "EFFECTIVE_ID_SUFFIX": ".dev",
        "EFFECTIVE_LABEL": "Brulion Dev",
        "EXPECTED_PACKAGE_ID": "io.github.januszbit.brulion.dev",
    },
)
rc, vals, _ = resolve_flavor({"BRULION_ANDROID_ID_SUFFIX": ".dev", "BRULION_ANDROID_LABEL": "Brulion Żółć"})
check(
    "explicit BRULION_ANDROID_LABEL overrides default side-by-side label (including Polish diacritics)",
    rc == 0 and vals.get("EFFECTIVE_LABEL") == "Brulion Żółć" and vals.get("EXPECTED_PACKAGE_ID") == "io.github.januszbit.brulion.dev",
)
rc, vals, _ = resolve_flavor({})
check(
    "plain build resolves empty suffix, empty label override, and base package ID",
    rc == 0
    and vals == {
        "PLAY_MODE": "0",
        "EFFECTIVE_ID_SUFFIX": "",
        "EFFECTIVE_LABEL": "",
        "EXPECTED_PACKAGE_ID": "io.github.januszbit.brulion",
    },
)
rc, _, err = resolve_flavor({"BRULION_ANDROID_ID_SUFFIX": "dev"})
check("missing leading dot in BRULION_ANDROID_ID_SUFFIX is refused", rc != 0 and "BRULION_ANDROID_ID_SUFFIX" in err)
rc, _, err = resolve_flavor({"BRULION_ANDROID_ID_SUFFIX": '.dev"; evil()'})
check("shell/Kotlin injection in BRULION_ANDROID_ID_SUFFIX is refused", rc != 0 and "BRULION_ANDROID_ID_SUFFIX" in err)
rc, _, err = resolve_flavor({"BRULION_ANDROID_PLAY": "yes"})
check("invalid BRULION_ANDROID_PLAY value is refused", rc != 0 and "BRULION_ANDROID_PLAY" in err)


# 10b. Google Play builds never ask GitHub for a newer release: resolve_flavor_config exports
#      BRULION_UPDATE_CHECK=0 (read at compile time by src-tauri/src/platform_desktop.rs) whenever
#      BRULION_ANDROID_PLAY=1, even over a value that would turn it on; other builds keep theirs.
def resolve_update_check(env_extra: dict[str, str] | None = None) -> tuple[int, str, str]:
    res = run_build_fn(
        'APP_IDENTIFIER="io.github.januszbit.brulion"\n'
        'APP_PRODUCT_NAME="Brulion"\n'
        'resolve_flavor_config\n'
        # A child process sees only exported variables: the Cargo build is one.
        'bash -c \'printf "CHILD_UPDATE_CHECK=%s\\n" "${BRULION_UPDATE_CHECK-<unset>}"\'\n',
        env_extra=env_extra,
    )
    value = ""
    for line in res.stdout.splitlines():
        if line.startswith("CHILD_UPDATE_CHECK="):
            value = line.partition("=")[2]
    return res.returncode, value, res.stderr


rc, out, _ = resolve_update_check({"BRULION_ANDROID_PLAY": "1"})
check("BRULION_ANDROID_PLAY=1 exports BRULION_UPDATE_CHECK=0 to the Cargo build", rc == 0 and out == "0")
rc, out, err = resolve_update_check({"BRULION_ANDROID_PLAY": "1", "BRULION_UPDATE_CHECK": "1"})
check(
    "BRULION_ANDROID_PLAY=1 forces BRULION_UPDATE_CHECK=0 over an explicit 1 (and says so)",
    rc == 0 and out == "0" and "BRULION_UPDATE_CHECK" in err,
)
rc, out, _ = resolve_update_check({"BRULION_ANDROID_PLAY": "1", "BRULION_UPDATE_CHECK": "0"})
check("BRULION_ANDROID_PLAY=1 keeps an explicit BRULION_UPDATE_CHECK=0", rc == 0 and out == "0")
rc, out, _ = resolve_update_check({})
check("a GitHub build leaves BRULION_UPDATE_CHECK unset (update check on)", rc == 0 and out == "<unset>")
rc, out, _ = resolve_update_check({"BRULION_ANDROID_PLAY": "0", "BRULION_UPDATE_CHECK": "0"})
check("a non-Play store build (F-Droid) keeps its BRULION_UPDATE_CHECK=0", rc == 0 and out == "0")
rc, out, _ = resolve_update_check({"BRULION_ANDROID_ID_SUFFIX": ".dev"})
check("a side-by-side .dev build leaves BRULION_UPDATE_CHECK unset", rc == 0 and out == "<unset>")

# 11. Gradle flavor transitions (.dev -> none -> .play -> .dev -> none), label updates, legacy
#     sticky suffix cleanup, and release manifest overlay transitions.
GRADLE_FULL = """import java.util.Properties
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
        // applicationIdSuffix = ".commented"
    }
    buildTypes {
        getByName("debug") {
            applicationIdSuffix = ".debug"
            isDebuggable = true
        }
        getByName("release") {
            optimization {
                enable = true
            }
        }
    }
}
"""

signing_spec = importlib.util.spec_from_file_location("tauri_android_signing", signing_script)
signing_mod = importlib.util.module_from_spec(signing_spec)
signing_spec.loader.exec_module(signing_mod)


def patch_flavor(gradle_path: pathlib.Path, suffix: str, label: str) -> subprocess.CompletedProcess[str]:
    return run_build_fn('patch_gradle_flavor "$1" "$2" "$3"', [str(gradle_path), suffix, label])


with tempfile.TemporaryDirectory() as td:
    root = pathlib.Path(td)
    gradle = root / "build.gradle.kts"
    gradle.write_text(GRADLE_FULL, encoding="utf-8")

    # .dev -> none -> .play -> .dev -> .play -> none
    r = patch_flavor(gradle, ".dev", "Brulion Dev")
    txt_dev = gradle.read_text(encoding="utf-8")
    check(
        "patch_gradle_flavor fresh -> .dev sets applicationIdSuffix and brulionLabel",
        r.returncode == 0
        and 'applicationIdSuffix = ".dev"' in txt_dev
        and 'manifestPlaceholders["brulionLabel"] = "Brulion Dev"' in txt_dev
        and txt_dev.count('applicationIdSuffix = ".debug"') == 1
        and '// applicationIdSuffix = ".commented"' in txt_dev,
    )

    r = patch_flavor(gradle, "", "")
    txt_none = gradle.read_text(encoding="utf-8")
    check(
        "patch_gradle_flavor .dev -> none removes suffix, label, and markers cleanly",
        r.returncode == 0
        and txt_none == GRADLE_FULL
        and 'applicationIdSuffix = ".dev"' not in txt_none
        and "brulionLabel" not in txt_none,
    )

    r = patch_flavor(gradle, ".play", "Brulion")
    txt_play = gradle.read_text(encoding="utf-8")
    check(
        "patch_gradle_flavor none -> .play sets .play and Brulion label",
        r.returncode == 0
        and 'applicationIdSuffix = ".play"' in txt_play
        and 'manifestPlaceholders["brulionLabel"] = "Brulion"' in txt_play
        and ".dev" not in txt_play,
    )

    r = patch_flavor(gradle, ".dev", 'Brulion Żółć "Beta" $1')
    txt_dev2 = gradle.read_text(encoding="utf-8")
    check(
        "patch_gradle_flavor .play -> .dev replaces suffix and escapes custom label cleanly",
        r.returncode == 0
        and 'applicationIdSuffix = ".dev"' in txt_dev2
        and 'manifestPlaceholders["brulionLabel"] = "Brulion Żółć \\"Beta\\" \\$1"' in txt_dev2
        and ".play" not in txt_dev2
        and txt_dev2.count("brulionLabel") == 1,
    )

    # Idempotency check
    r = patch_flavor(gradle, ".dev", 'Brulion Żółć "Beta" $1')
    check("patch_gradle_flavor is idempotent", r.returncode == 0 and gradle.read_text(encoding="utf-8") == txt_dev2)

    # Direct .dev -> .play transition without intermediate none
    r = patch_flavor(gradle, ".play", "Brulion")
    check(
        "patch_gradle_flavor .dev -> .play directly replaces suffix and label",
        r.returncode == 0 and gradle.read_text(encoding="utf-8") == txt_play,
    )

    # Compatibility with tauri-android-signing.py and patch-version-codes
    signed_text, _ = signing_mod.patch_text(txt_play)
    check(
        "flavor-patched build.gradle.kts verifies cleanly with tauri-android-signing.py",
        'applicationIdSuffix = ".play"' in signed_text and signing_mod.verify_text(signed_text) == [],
    )
    signed_gradle = root / "signed.gradle.kts"
    signed_gradle.write_text(signed_text, encoding="utf-8")
    check(
        "transitioning suffix on signing-patched gradle preserves valid signing structure",
        patch_flavor(signed_gradle, "", "").returncode == 0
        and 'applicationIdSuffix = ".play"' not in signed_gradle.read_text(encoding="utf-8")
        and signing_mod.verify_text(signed_gradle.read_text(encoding="utf-8")) == [],
    )

    # Legacy unmarked sticky suffix from old tauri-android-build.sh
    legacy_gradle = root / "legacy.gradle.kts"
    legacy_text = GRADLE_FULL.replace(
        "defaultConfig {\n",
        'defaultConfig {\n        applicationIdSuffix = ".dev"\n        manifestPlaceholders["brulionLabel"] = "Brulion Dev"\n',
        1,
    )
    legacy_gradle.write_text(legacy_text, encoding="utf-8")
    r = patch_flavor(legacy_gradle, "", "")
    check(
        "patch_gradle_flavor cleans legacy unmarked sticky .dev suffix on transition to none",
        r.returncode == 0 and legacy_gradle.read_text(encoding="utf-8") == GRADLE_FULL,
    )
    legacy_gradle.write_text(legacy_text, encoding="utf-8")
    r = patch_flavor(legacy_gradle, ".play", "Brulion")
    check(
        "patch_gradle_flavor replaces legacy unmarked sticky .dev suffix with .play without duplicates",
        r.returncode == 0
        and legacy_gradle.read_text(encoding="utf-8") == txt_play,
    )

    # CRLF line endings preserved
    crlf_gradle = root / "crlf.gradle.kts"
    crlf_gradle.write_bytes(GRADLE_FULL.replace("\n", "\r\n").encode("utf-8"))
    r = patch_flavor(crlf_gradle, ".play", "Brulion")
    crlf_bytes = crlf_gradle.read_bytes()
    check(
        "patch_gradle_flavor preserves CRLF line endings",
        r.returncode == 0 and b'applicationIdSuffix = ".play"' in crlf_bytes and crlf_bytes.count(b"\r\n") == crlf_bytes.count(b"\n"),
    )

    # Error handling: half markers, missing defaultConfig, bad suffix
    broken_gradle = root / "broken.gradle.kts"
    broken_gradle.write_text(GRADLE_FULL.replace("defaultConfig {\n", "defaultConfig {\n        // >>> brulion-flavor\n", 1), encoding="utf-8")
    r_broken = patch_flavor(broken_gradle, ".play", "Brulion")
    check("patch_gradle_flavor refuses half-patched markers", r_broken.returncode != 0 and "brulion-flavor" in r_broken.stderr)
    no_dc = root / "no_dc.gradle.kts"
    no_dc.write_text("android {\n    compileSdk = 37\n}\n", encoding="utf-8")
    r_nodc = patch_flavor(no_dc, ".play", "Brulion")
    check("patch_gradle_flavor refuses gradle file without defaultConfig", r_nodc.returncode != 0 and "defaultConfig" in r_nodc.stderr)
    r_badsuf = patch_flavor(gradle, "play", "Brulion")
    check("patch_gradle_flavor refuses invalid suffix without leading dot", r_badsuf.returncode != 0 and "suffix" in r_badsuf.stderr)

    # Release manifest overlay transitions: Play + beside -> dev beside -> plain none
    gen_dir = root / "gen" / "android"
    (gen_dir / "app" / "src" / "main").mkdir(parents=True, exist_ok=True)
    release_manifest = gen_dir / "app" / "src" / "release" / "AndroidManifest.xml"
    r = run_build_fn('apply_release_manifest_overlays "$1" "$2" "$3"', [str(gen_dir), "1", "Brulion"])
    if r.returncode == 0 and release_manifest.is_file():
        mroot = ET.parse(release_manifest).getroot()
        ans = "{http://schemas.android.com/apk/res/android}"
        tns = "{http://schemas.android.com/tools}"
        removed_perms = {
            el.attrib.get(f"{ans}name")
            for el in mroot.findall("uses-permission")
            if el.attrib.get(f"{tns}node") == "remove"
        }
        app_el = mroot.find("application")
        play_overlay_ok = (
            {
                "android.permission.MANAGE_EXTERNAL_STORAGE",
                "android.permission.READ_EXTERNAL_STORAGE",
                "android.permission.WRITE_EXTERNAL_STORAGE",
                "android.permission.USE_EXACT_ALARM",
            }
            <= removed_perms
            and app_el is not None
            and app_el.attrib.get(f"{ans}label") == "${brulionLabel}"
            and "android:label" in app_el.attrib.get(f"{tns}replace", "")
            and "android:requestLegacyExternalStorage" in app_el.attrib.get(f"{tns}remove", "")
        )
    else:
        play_overlay_ok = False
    check("apply_release_manifest_overlays Play merges play + beside manifest overlays cleanly", play_overlay_ok)

    r = run_build_fn('apply_release_manifest_overlays "$1" "$2" "$3"', [str(gen_dir), "0", "Brulion Dev"])
    dev_overlay_ok = (
        r.returncode == 0
        and release_manifest.is_file()
        and "MANAGE_EXTERNAL_STORAGE" not in release_manifest.read_text(encoding="utf-8")
        and "${brulionLabel}" in release_manifest.read_text(encoding="utf-8")
    )
    check("apply_release_manifest_overlays Play -> dev drops Play permission removals and keeps label overlay", dev_overlay_ok)

    r = run_build_fn('apply_release_manifest_overlays "$1" "$2" "$3"', [str(gen_dir), "0", ""])
    check("apply_release_manifest_overlays dev -> plain removes src/release/AndroidManifest.xml", r.returncode == 0 and not release_manifest.exists())

    r = run_build_fn('apply_release_manifest_overlays "$1" "$2" "$3" "$4"', [str(gen_dir), "1", "Brulion", str(root / "missing.xml")])
    check("apply_release_manifest_overlays refuses Play build when play manifest overlay is missing", r.returncode != 0 and "missing.xml" in r.stderr)

# 12. Play manifest/package validation for BOTH APK (binary AXML: UTF-8 and UTF-16LE) and AAB
#     (protobuf aapt.pb.XmlNode).
ANDROID_NS_URI = "http://schemas.android.com/apk/res/android"
AXML_NONE = 0xFFFFFFFF
AXML_ATTR_IDS = {
    "label": 0x01010001,
    "name": 0x01010003,
    "versionCode": 0x0101021B,
    "requestLegacyExternalStorage": 0x01010602,
    "allowBackup": 0x01010280,
    "fullBackupContent": 0x010104EB,
    "dataExtractionRules": 0x0101063E,
}

# What the application element says about Android's own backup (the plugin's
# AndroidManifest.xml): "rules" = allowBackup + fullBackupContent + dataExtractionRules naming
# the res/xml rules that leave out the keychain's secrets; the others are what a regression
# would ship.
BACKUP_ATTRS = {
    "rules": [("allowBackup", True), ("fullBackupContent", ("ref", 0x7F150000)), ("dataExtractionRules", ("ref", 0x7F150001))],
    "none": [],
    "allow-only": [("allowBackup", True)],
    "no-extraction": [("allowBackup", True), ("fullBackupContent", ("ref", 0x7F150000))],
    "no-full-backup": [("allowBackup", True), ("dataExtractionRules", ("ref", 0x7F150001))],
    "disabled": [("allowBackup", False)],
    "disabled-with-rules": [("allowBackup", False), ("dataExtractionRules", ("ref", 0x7F150001))],
    "literal-rules": [("allowBackup", True), ("fullBackupContent", "true"), ("dataExtractionRules", "res/xml/x.xml")],
}


def axml_chunk(kind: int, header: bytes, body: bytes = b"") -> bytes:
    header_size = 8 + len(header)
    return struct.pack("<HHI", kind, header_size, header_size + len(body)) + header + body


def build_axml_manifest(
    package: str | None,
    permissions: list[str] = (),
    sdk23_permissions: list[str] = (),
    label: object = "Brulion",
    request_legacy_external_storage: bool | None = None,
    utf8: bool = True,
    backup: str = "rules",
) -> bytes:
    strings: list[str] = list(AXML_ATTR_IDS)
    nodes = bytearray()

    def sidx(text: str) -> int:
        if text not in strings:
            strings.append(text)
        return strings.index(text)

    def start(tag: str, attrs: list[tuple[str, str, object]]) -> None:
        body = bytearray(struct.pack("<IIHHHHHH", AXML_NONE, sidx(tag), 20, 20, len(attrs), 0, 0, 0))
        for ns, name, val in attrs:
            raw = AXML_NONE
            if isinstance(val, tuple) and val[0] == "ref":
                vtype, vdata = 0x01, val[1]
            elif isinstance(val, bool):
                vtype, vdata = 0x12, AXML_NONE if val else 0
            elif isinstance(val, int):
                vtype, vdata = 0x10, val
            else:
                vtype, vdata = 0x03, sidx(str(val))
                raw = vdata
            body += struct.pack(
                "<IIIHBBI",
                sidx(ns) if ns else AXML_NONE,
                sidx(name),
                raw,
                8,
                0,
                vtype,
                vdata,
            )
        nodes.extend(axml_chunk(0x0102, struct.pack("<II", 1, AXML_NONE), bytes(body)))

    def end(tag: str) -> None:
        nodes.extend(axml_chunk(0x0103, struct.pack("<II", 1, AXML_NONE), struct.pack("<II", AXML_NONE, sidx(tag))))

    manifest_attrs: list[tuple[str, str, object]] = [(ANDROID_NS_URI, "versionCode", 480012)]
    if package is not None:
        manifest_attrs.append(("", "package", package))
    start("manifest", manifest_attrs)
    for perm in permissions:
        start("uses-permission", [(ANDROID_NS_URI, "name", perm)])
        end("uses-permission")
    for perm in sdk23_permissions:
        start("uses-permission-sdk-23", [(ANDROID_NS_URI, "name", perm)])
        end("uses-permission-sdk-23")
    app_attrs: list[tuple[str, str, object]] = []
    if label is not None:
        app_attrs.append((ANDROID_NS_URI, "label", label))
    if request_legacy_external_storage is not None:
        app_attrs.append((ANDROID_NS_URI, "requestLegacyExternalStorage", request_legacy_external_storage))
    app_attrs += [(ANDROID_NS_URI, name, val) for name, val in BACKUP_ATTRS[backup]]
    start("application", app_attrs)
    end("application")
    end("manifest")

    ns_start = axml_chunk(0x0100, struct.pack("<II", 1, AXML_NONE), struct.pack("<II", sidx("android"), sidx(ANDROID_NS_URI)))
    ns_end = axml_chunk(0x0101, struct.pack("<II", 1, AXML_NONE), struct.pack("<II", sidx("android"), sidx(ANDROID_NS_URI)))

    sdata = bytearray()
    offsets = bytearray()
    flags = 0x0100 if utf8 else 0
    for text in strings:
        offsets += struct.pack("<I", len(sdata))
        if utf8:
            u16_len = len(text.encode("utf-16-le")) // 2
            enc = text.encode("utf-8")
            for n in (u16_len, len(enc)):
                if n >= 0x80:
                    sdata += bytes([0x80 | ((n >> 8) & 0x7F), n & 0xFF])
                else:
                    sdata.append(n)
            sdata += enc + b"\x00"
        else:
            enc = text.encode("utf-16-le")
            sdata += struct.pack("<H", len(enc) // 2) + enc + b"\x00\x00"
    sdata += b"\x00" * (-len(sdata) % 4)
    pool = axml_chunk(
        0x0001,
        struct.pack("<IIIII", len(strings), 0, flags, 28 + len(offsets), 0),
        bytes(offsets) + bytes(sdata),
    )
    res_map = axml_chunk(0x0180, b"", b"".join(struct.pack("<I", rid) for rid in AXML_ATTR_IDS.values()))
    return axml_chunk(0x0003, b"", pool + res_map + ns_start + bytes(nodes) + ns_end)


def pb_varint(n: int) -> bytes:
    if n < 0:
        n &= (1 << 64) - 1
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        out.append(b | 0x80 if n else b)
        if not n:
            break
    return bytes(out)


def pb_bytes(field_no: int, payload: bytes) -> bytes:
    return pb_varint((field_no << 3) | 2) + pb_varint(len(payload)) + payload


def pb_str(field_no: int, text: str) -> bytes:
    return pb_bytes(field_no, text.encode("utf-8"))


def pb_int(field_no: int, val: int) -> bytes:
    return pb_varint((field_no << 3) | 0) + pb_varint(val)


def pb_attr(ns: str, name: str, value: object, res_id: int = 0) -> bytes:
    out = b""
    if ns:
        out += pb_str(1, ns)
    out += pb_str(2, name)
    if isinstance(value, bool):
        if res_id:
            out += pb_int(5, res_id)
        out += pb_bytes(6, pb_bytes(7, pb_int(8, 1 if value else 0)))
    elif isinstance(value, tuple) and value[0] == "ref":
        if res_id:
            out += pb_int(5, res_id)
        out += pb_bytes(6, pb_bytes(1, pb_int(2, value[1])))
    else:
        out += pb_str(3, str(value))
        if res_id:
            out += pb_int(5, res_id)
    return out


def pb_element(name: str, attrs: list[bytes], children: list[bytes] = ()) -> bytes:
    body = pb_str(3, name)
    for a in attrs:
        body += pb_bytes(4, a)
    for c in children:
        body += pb_bytes(5, pb_bytes(1, c))
    return body


def build_pb_manifest(
    package: str | None,
    permissions: list[str] = (),
    sdk23_permissions: list[str] = (),
    label: object = "Brulion",
    request_legacy_external_storage: bool | None = None,
    backup: str = "rules",
) -> bytes:
    attrs = [pb_attr(ANDROID_NS_URI, "versionCode", "480010", 0x0101021B)]
    if package is not None:
        attrs.append(pb_attr("", "package", package))
    children: list[bytes] = []
    for perm in permissions:
        children.append(pb_element("uses-permission", [pb_attr(ANDROID_NS_URI, "name", perm, 0x01010003)]))
    for perm in sdk23_permissions:
        children.append(pb_element("uses-permission-sdk-23", [pb_attr(ANDROID_NS_URI, "name", perm, 0x01010003)]))
    app_attrs: list[bytes] = []
    if label is not None:
        app_attrs.append(pb_attr(ANDROID_NS_URI, "label", label, 0x01010001))
    if request_legacy_external_storage is not None:
        app_attrs.append(pb_attr(ANDROID_NS_URI, "requestLegacyExternalStorage", request_legacy_external_storage, 0x01010602))
    app_attrs += [pb_attr(ANDROID_NS_URI, name, val, AXML_ATTR_IDS[name]) for name, val in BACKUP_ATTRS[backup]]
    children.append(pb_element("application", app_attrs))
    return pb_bytes(1, pb_element("manifest", attrs, children))


def write_pkg(path: pathlib.Path, member: str, data: bytes) -> pathlib.Path:
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr(member, data)
    return path


def verify_manifest(
    kind: str,
    path: pathlib.Path,
    expected_pkg: str,
    expected_label: str = "",
    play: bool = False,
) -> subprocess.CompletedProcess[str]:
    args = ["--kind", kind, "--path", str(path), "--expected-package", expected_pkg]
    if expected_label:
        args += ["--expected-label", expected_label]
    if play:
        args.append("--play")
    return run_build_fn('verify_package_manifest "$@"', args)


SAFE_PLAY_PERMS = [
    "android.permission.POST_NOTIFICATIONS",
    "android.permission.SCHEDULE_EXACT_ALARM",
    "android.permission.FOREGROUND_SERVICE",
    "android.permission.FOREGROUND_SERVICE_DATA_SYNC",
    "android.permission.USE_BIOMETRIC",
    "android.permission.INTERNET",
]

with tempfile.TemporaryDirectory() as td:
    root = pathlib.Path(td)

    # Clean Play APK (both UTF-8 and UTF-16LE AXML string pools) & clean Play AAB
    play_apk_utf8 = write_pkg(
        root / "play-utf8.apk",
        "AndroidManifest.xml",
        build_axml_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS, label="Brulion", utf8=True),
    )
    play_apk_utf16 = write_pkg(
        root / "play-utf16.apk",
        "AndroidManifest.xml",
        build_axml_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS, label="Brulion", utf8=False),
    )
    play_aab_ok = write_pkg(
        root / "play-ok.aab",
        "base/manifest/AndroidManifest.xml",
        build_pb_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS, label="Brulion", request_legacy_external_storage=False),
    )
    check(
        "verify_package_manifest accepts clean Play APK (UTF-8 AXML) with .play package ID and Brulion label",
        verify_manifest("apk", play_apk_utf8, "io.github.januszbit.brulion.play", "Brulion", play=True).returncode == 0,
    )
    check(
        "verify_package_manifest accepts clean Play APK (UTF-16LE AXML) with .play package ID and Brulion label",
        verify_manifest("apk", play_apk_utf16, "io.github.januszbit.brulion.play", "Brulion", play=True).returncode == 0,
    )
    check(
        "verify_package_manifest accepts clean Play AAB (protobuf XML) with .play package ID and Brulion label",
        verify_manifest("aab", play_aab_ok, "io.github.januszbit.brulion.play", "Brulion", play=True).returncode == 0,
    )

    # Wrong package ID refused for both APK and AAB
    wrong_pkg_apk = write_pkg(
        root / "wrong-pkg.apk",
        "AndroidManifest.xml",
        build_axml_manifest("io.github.januszbit.brulion", SAFE_PLAY_PERMS, label="Brulion"),
    )
    wrong_pkg_aab = write_pkg(
        root / "wrong-pkg.aab",
        "base/manifest/AndroidManifest.xml",
        build_pb_manifest("io.github.januszbit.brulion", SAFE_PLAY_PERMS, label="Brulion"),
    )
    r_wp_apk = verify_manifest("apk", wrong_pkg_apk, "io.github.januszbit.brulion.play", "Brulion", play=True)
    r_wp_aab = verify_manifest("aab", wrong_pkg_aab, "io.github.januszbit.brulion.play", "Brulion", play=True)
    check(
        "verify_package_manifest refuses Play APK with wrong package ID (io.github.januszbit.brulion)",
        r_wp_apk.returncode != 0 and "io.github.januszbit.brulion.play" in r_wp_apk.stderr,
    )
    check(
        "verify_package_manifest refuses Play AAB with wrong package ID (io.github.januszbit.brulion)",
        r_wp_aab.returncode != 0 and "io.github.januszbit.brulion.play" in r_wp_aab.stderr,
    )

    # Wrong label / unresolved label refused when expected
    wrong_label_apk = write_pkg(
        root / "wrong-label.apk",
        "AndroidManifest.xml",
        build_axml_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS, label="Brulion Dev"),
    )
    ref_label_aab = write_pkg(
        root / "ref-label.aab",
        "base/manifest/AndroidManifest.xml",
        build_pb_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS, label=("ref", 0x7F0D0001)),
    )
    r_wl_apk = verify_manifest("apk", wrong_label_apk, "io.github.januszbit.brulion.play", "Brulion", play=True)
    r_rl_aab = verify_manifest("aab", ref_label_aab, "io.github.januszbit.brulion.play", "Brulion", play=True)
    check(
        "verify_package_manifest refuses Play APK with wrong launcher label (Brulion Dev)",
        r_wl_apk.returncode != 0 and "Brulion Dev" in r_wl_apk.stderr,
    )
    check(
        "verify_package_manifest refuses Play AAB whose label was not replaced by explicit literal",
        r_rl_aab.returncode != 0 and "label" in r_rl_aab.stderr,
    )

    # Forbidden Play permissions & requestLegacyExternalStorage refused in BOTH APK and AAB
    for perm in (
        "android.permission.MANAGE_EXTERNAL_STORAGE",
        "android.permission.USE_EXACT_ALARM",
        "android.permission.READ_EXTERNAL_STORAGE",
        "android.permission.WRITE_EXTERNAL_STORAGE",
    ):
        short = perm.rsplit(".", 1)[-1]
        bad_apk = write_pkg(
            root / f"bad-{short}.apk",
            "AndroidManifest.xml",
            build_axml_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS + [perm], label="Brulion"),
        )
        bad_aab = write_pkg(
            root / f"bad-{short}.aab",
            "base/manifest/AndroidManifest.xml",
            build_pb_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS + [perm], label="Brulion"),
        )
        r_apk = verify_manifest("apk", bad_apk, "io.github.januszbit.brulion.play", "Brulion", play=True)
        r_aab = verify_manifest("aab", bad_aab, "io.github.januszbit.brulion.play", "Brulion", play=True)
        check(f"verify_package_manifest refuses Play APK containing {short}", r_apk.returncode != 0 and short in r_apk.stderr)
        check(f"verify_package_manifest refuses Play AAB containing {short}", r_aab.returncode != 0 and short in r_aab.stderr)

    sdk23_apk = write_pkg(
        root / "sdk23.apk",
        "AndroidManifest.xml",
        build_axml_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS, sdk23_permissions=["android.permission.MANAGE_EXTERNAL_STORAGE"], label="Brulion"),
    )
    sdk23_aab = write_pkg(
        root / "sdk23.aab",
        "base/manifest/AndroidManifest.xml",
        build_pb_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS, sdk23_permissions=["android.permission.MANAGE_EXTERNAL_STORAGE"], label="Brulion"),
    )
    r_s23_apk = verify_manifest("apk", sdk23_apk, "io.github.januszbit.brulion.play", "Brulion", play=True)
    r_s23_aab = verify_manifest("aab", sdk23_aab, "io.github.januszbit.brulion.play", "Brulion", play=True)
    check(
        "verify_package_manifest refuses Play APK with forbidden uses-permission-sdk-23",
        r_s23_apk.returncode != 0 and "MANAGE_EXTERNAL_STORAGE" in r_s23_apk.stderr,
    )
    check(
        "verify_package_manifest refuses Play AAB with forbidden uses-permission-sdk-23",
        r_s23_aab.returncode != 0 and "MANAGE_EXTERNAL_STORAGE" in r_s23_aab.stderr,
    )

    legacy_flag_apk = write_pkg(
        root / "legacy-flag.apk",
        "AndroidManifest.xml",
        build_axml_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS, label="Brulion", request_legacy_external_storage=True),
    )
    legacy_flag_aab = write_pkg(
        root / "legacy-flag.aab",
        "base/manifest/AndroidManifest.xml",
        build_pb_manifest("io.github.januszbit.brulion.play", SAFE_PLAY_PERMS, label="Brulion", request_legacy_external_storage=True),
    )
    r_lf_apk = verify_manifest("apk", legacy_flag_apk, "io.github.januszbit.brulion.play", "Brulion", play=True)
    r_lf_aab = verify_manifest("aab", legacy_flag_aab, "io.github.januszbit.brulion.play", "Brulion", play=True)
    check(
        "verify_package_manifest refuses Play APK with requestLegacyExternalStorage=true",
        r_lf_apk.returncode != 0 and "requestLegacyExternalStorage" in r_lf_apk.stderr,
    )
    check(
        "verify_package_manifest refuses Play AAB with requestLegacyExternalStorage=true",
        r_lf_aab.returncode != 0 and "requestLegacyExternalStorage" in r_lf_aab.stderr,
    )

    # Non-Play (GitHub / F-Droid) packages keep full permissions and @string/app_name label,
    # while still catching sticky wrong package IDs.
    gh_perms = SAFE_PLAY_PERMS + [
        "android.permission.MANAGE_EXTERNAL_STORAGE",
        "android.permission.USE_EXACT_ALARM",
    ]
    gh_apk = write_pkg(
        root / "gh.apk",
        "AndroidManifest.xml",
        build_axml_manifest("io.github.januszbit.brulion", gh_perms, label=("ref", 0x7F0D0001), request_legacy_external_storage=True),
    )
    gh_aab = write_pkg(
        root / "gh.aab",
        "base/manifest/AndroidManifest.xml",
        build_pb_manifest("io.github.januszbit.brulion", gh_perms, label=("ref", 0x7F0D0001), request_legacy_external_storage=True),
    )
    check(
        "verify_package_manifest accepts non-Play APK with full permissions and @string/app_name label",
        verify_manifest("apk", gh_apk, "io.github.januszbit.brulion", play=False).returncode == 0,
    )
    check(
        "verify_package_manifest accepts non-Play AAB with full permissions and @string/app_name label",
        verify_manifest("aab", gh_aab, "io.github.januszbit.brulion", play=False).returncode == 0,
    )
    r_stale = verify_manifest("apk", gh_apk, "io.github.januszbit.brulion.dev", play=False)
    check(
        "verify_package_manifest refuses non-Play APK carrying stale .dev package ID",
        r_stale.returncode != 0 and "io.github.januszbit.brulion.dev" in r_stale.stderr,
    )

    # Polish diacritics in UTF-8 AXML label
    pl_apk = write_pkg(
        root / "pl.apk",
        "AndroidManifest.xml",
        build_axml_manifest("io.github.januszbit.brulion.dev", SAFE_PLAY_PERMS, label="Brulion Żółć", utf8=True),
    )
    r_pl_bad = verify_manifest("apk", pl_apk, "io.github.januszbit.brulion.dev", "Brulion Dev", play=False)
    check(
        "verify_package_manifest handles UTF-8 Polish diacritics in APK label",
        verify_manifest("apk", pl_apk, "io.github.januszbit.brulion.dev", "Brulion Żółć", play=False).returncode == 0
        and r_pl_bad.returncode != 0
        and "Brulion Żółć" in r_pl_bad.stderr,
    )

    # Corrupt / truncated / missing manifests are refused (fail-closed)
    bad_zip = root / "not-a-zip.aab"
    bad_zip.write_text("zażółć\n", encoding="utf-8")
    r_bzip = verify_manifest("aab", bad_zip, "io.github.januszbit.brulion.play", play=True)
    check("verify_package_manifest refuses non-ZIP package", r_bzip.returncode != 0 and "AndroidManifest.xml" in r_bzip.stderr)
    corrupt_aab = write_pkg(root / "corrupt.aab", "base/manifest/AndroidManifest.xml", b"\x0a\x7ftruncated")
    r_corr = verify_manifest("aab", corrupt_aab, "io.github.januszbit.brulion.play", play=True)
    check("verify_package_manifest refuses truncated protobuf AAB manifest", r_corr.returncode != 0 and "malformed" in r_corr.stderr)
    missing_pkg_aab = write_pkg(root / "nopkg.aab", "base/manifest/AndroidManifest.xml", build_pb_manifest(None, SAFE_PLAY_PERMS))
    r_nopkg = verify_manifest("aab", missing_pkg_aab, "io.github.januszbit.brulion.play", play=True)
    check("verify_package_manifest refuses manifest missing package attribute", r_nopkg.returncode != 0 and "package" in r_nopkg.stderr)

    # Android's own backup (Auto Backup to Google, adb backup, the transfer to a new phone) must
    # follow the plugin's rules that leave out the keychain's secrets (<dataDir>/.brulion-keystore):
    # every package, Play or not, names both rule files. allowBackup="false" alone is not enough:
    # Android 12+ still transfers the data between devices without dataExtractionRules.
    for play in (True, False):
        pkg = "io.github.januszbit.brulion.play" if play else "io.github.januszbit.brulion"
        flavor = "Play" if play else "non-Play"
        for kind, member in (("apk", "AndroidManifest.xml"), ("aab", "base/manifest/AndroidManifest.xml")):
            for backup in ("none", "allow-only", "no-extraction", "no-full-backup", "disabled", "literal-rules"):
                data = (
                    build_axml_manifest(pkg, SAFE_PLAY_PERMS, label="Brulion", backup=backup)
                    if kind == "apk"
                    else build_pb_manifest(pkg, SAFE_PLAY_PERMS, label="Brulion", backup=backup)
                )
                path = write_pkg(root / f"backup-{flavor}-{backup}.{kind}", member, data)
                r_bk = verify_manifest(kind, path, pkg, "Brulion", play=play)
                check(
                    f"verify_package_manifest refuses {flavor} {kind.upper()} whose backup would take secrets or device state ({backup})",
                    r_bk.returncode != 0 and ".brulion-keystore" in r_bk.stderr and "vaults" in r_bk.stderr,
                )
            for backup in ("rules", "disabled-with-rules"):
                data = (
                    build_axml_manifest(pkg, SAFE_PLAY_PERMS, label="Brulion", backup=backup)
                    if kind == "apk"
                    else build_pb_manifest(pkg, SAFE_PLAY_PERMS, label="Brulion", backup=backup)
                )
                path = write_pkg(root / f"backup-ok-{flavor}-{backup}.{kind}", member, data)
                r_ok = verify_manifest(kind, path, pkg, "Brulion", play=play)
                check(
                    f"verify_package_manifest accepts {flavor} {kind.upper()} with the backup rules ({backup})",
                    r_ok.returncode == 0,
                )

# 12b. Backup rules XML verification (verify_backup_rules): both XML files exclude
#      `.brulion-keystore`, `models`, and `vaults` from domain="root" in Auto Backup,
#      E2EE cloud backup, and device-to-device transfer, with no <include> rules.
backup_xml_dir = repo_root / "src-tauri" / "plugins" / "brulion-android" / "android" / "src" / "main" / "res" / "xml"
r_repo_xml = run_build_fn('verify_backup_rules "$1"', [str(backup_xml_dir)])
check(
    "verify_backup_rules accepts the repository backup rules XML files",
    r_repo_xml.returncode == 0,
)
with tempfile.TemporaryDirectory() as td:
    root = pathlib.Path(td)
    full_xml_src = (backup_xml_dir / "brulion_backup_rules.xml").read_text(encoding="utf-8")
    extract_xml_src = (backup_xml_dir / "brulion_data_extraction_rules.xml").read_text(encoding="utf-8")

    def run_xml_case(name: str, full_text: str | None, extract_text: str | None) -> subprocess.CompletedProcess[str]:
        case_dir = root / name
        case_dir.mkdir(parents=True, exist_ok=True)
        if full_text is not None:
            (case_dir / "brulion_backup_rules.xml").write_text(full_text, encoding="utf-8")
        if extract_text is not None:
            (case_dir / "brulion_data_extraction_rules.xml").write_text(extract_text, encoding="utf-8")
        return run_build_fn('verify_backup_rules "$1"', [str(case_dir)])

    r_no_vaults_full = run_xml_case(
        "no-vaults-full",
        full_xml_src.replace('<exclude domain="root" path="vaults" />', ""),
        extract_xml_src,
    )
    check(
        "verify_backup_rules refuses brulion_backup_rules.xml without vaults exclusion",
        r_no_vaults_full.returncode != 0 and "vaults" in r_no_vaults_full.stderr,
    )
    r_no_vaults_cloud = run_xml_case(
        "no-vaults-cloud",
        full_xml_src,
        extract_xml_src.replace('<exclude domain="root" path="vaults" />', "", 1),
    )
    check(
        "verify_backup_rules refuses <cloud-backup> without vaults exclusion",
        r_no_vaults_cloud.returncode != 0 and "vaults" in r_no_vaults_cloud.stderr,
    )
    r_no_vaults_transfer = run_xml_case(
        "no-vaults-transfer",
        full_xml_src,
        extract_xml_src[::-1].replace('<exclude domain="root" path="vaults" />'[::-1], "", 1)[::-1],
    )
    check(
        "verify_backup_rules refuses <device-transfer> without vaults exclusion",
        r_no_vaults_transfer.returncode != 0 and "vaults" in r_no_vaults_transfer.stderr,
    )
    r_wrong_domain = run_xml_case(
        "wrong-domain",
        full_xml_src.replace('domain="root" path="vaults"', 'domain="file" path="vaults"'),
        extract_xml_src,
    )
    check(
        "verify_backup_rules refuses vaults excluded under wrong domain (file instead of root)",
        r_wrong_domain.returncode != 0 and "vaults" in r_wrong_domain.stderr,
    )
    r_no_e2e = run_xml_case(
        "no-e2e",
        full_xml_src,
        extract_xml_src.replace(' disableIfNoEncryptionCapabilities="true"', ""),
    )
    check(
        "verify_backup_rules refuses <cloud-backup> without disableIfNoEncryptionCapabilities=true",
        r_no_e2e.returncode != 0 and "disableIfNoEncryptionCapabilities" in r_no_e2e.stderr,
    )
    r_include = run_xml_case(
        "with-include",
        full_xml_src.replace("</full-backup-content>", '    <include domain="root" path="." />\n</full-backup-content>'),
        extract_xml_src,
    )
    check(
        "verify_backup_rules refuses <include> rules",
        r_include.returncode != 0 and "<include>" in r_include.stderr,
    )
    r_missing = run_xml_case("missing-file", full_xml_src, None)
    check(
        "verify_backup_rules refuses missing brulion_data_extraction_rules.xml",
        r_missing.returncode != 0 and "brulion_data_extraction_rules.xml" in r_missing.stderr,
    )

# 13. .github/workflows/tauri-android.yml exposes id_suffix, app_label, and Play .play/Brulion
#     defaults in both workflow_dispatch and workflow_call, and parses cleanly as YAML.
wf_text = workflow_path.read_text(encoding="utf-8")
try:
    import yaml  # type: ignore[import-not-found]
except ImportError:
    yaml = None

if yaml is not None:
    wf_doc = yaml.safe_load(wf_text)
    wf_on = wf_doc.pop(True) if True in wf_doc else wf_doc.get("on", {})
    check("tauri-android.yml parses cleanly as YAML with jobs", isinstance(wf_doc, dict) and isinstance(wf_doc.get("jobs"), dict))
    for trigger in ("workflow_dispatch", "workflow_call"):
        inputs = wf_on[trigger]["inputs"]
        check(
            f"tauri-android.yml {trigger} exposes id_suffix string input",
            "id_suffix" in inputs and inputs["id_suffix"].get("type") == "string" and inputs["id_suffix"].get("default") == "",
        )
        check(
            f"tauri-android.yml {trigger} exposes app_label string input",
            "app_label" in inputs and inputs["app_label"].get("type") == "string" and inputs["app_label"].get("default") == "",
        )
    pr_paths = wf_on.get("pull_request", {}).get("paths", [])
    check(
        "tauri-android.yml pull_request.paths covers android/play and android/beside manifests",
        "android/play/AndroidManifest.xml" in pr_paths and "android/beside/AndroidManifest.xml" in pr_paths,
    )
    build_step = next(s for s in wf_doc["jobs"]["apk"]["steps"] if s.get("id") == "build")
    build_env = build_step.get("env", {})
    check(
        "tauri-android.yml apk build passes BRULION_ANDROID_ID_SUFFIX defaulting to .play on play=true",
        "inputs.id_suffix" in str(build_env.get("BRULION_ANDROID_ID_SUFFIX", ""))
        and ".play" in str(build_env.get("BRULION_ANDROID_ID_SUFFIX", ""))
        and "inputs.play" in str(build_env.get("BRULION_ANDROID_ID_SUFFIX", "")),
    )
    check(
        "tauri-android.yml apk build passes BRULION_ANDROID_LABEL defaulting to Brulion on play=true",
        "inputs.app_label" in str(build_env.get("BRULION_ANDROID_LABEL", ""))
        and "Brulion" in str(build_env.get("BRULION_ANDROID_LABEL", ""))
        and "inputs.play" in str(build_env.get("BRULION_ANDROID_LABEL", "")),
    )
else:
    check("tauri-android.yml defines id_suffix input", "id_suffix:" in wf_text)
    check("tauri-android.yml defines app_label input", "app_label:" in wf_text)
    check(
        "tauri-android.yml passes BRULION_ANDROID_ID_SUFFIX with .play default",
        "BRULION_ANDROID_ID_SUFFIX:" in wf_text and ".play" in wf_text,
    )
    check(
        "tauri-android.yml passes BRULION_ANDROID_LABEL with Brulion default",
        "BRULION_ANDROID_LABEL:" in wf_text and "Brulion" in wf_text,
    )
    check(
        "tauri-android.yml pull_request.paths covers android/play/AndroidManifest.xml",
        "android/play/AndroidManifest.xml" in wf_text,
    )

# 13b. The rust stage compiles libbrulion_lib.so, so it is the stage that must know a build is the
#      Google Play one: resolve_flavor_config exports BRULION_UPDATE_CHECK=0 only under
#      BRULION_ANDROID_PLAY=1 (10b). It gets the flavor the package stage gets, and a Play build's
#      Cargo cache shares no key with another build's. Read from the workflow's text and evaluated
#      as GitHub would, so these checks run without PyYAML too.
import re


def gha_eval(template: str, ctx: dict[str, object]) -> str:
    """A workflow value with its `${{ … }}` evaluated: names, 'strings', `!`, `&&`, `||`, `()`."""

    def truthy(value: object) -> bool:
        return value not in (None, False, "", 0)

    def render(value: object) -> str:
        if value is None:
            return ""
        if isinstance(value, bool):
            return "true" if value else "false"
        return str(value)

    def evaluate(expr: str) -> object:
        tokens = re.findall(r"'(?:[^']|'')*'|&&|\|\||[!()]|[A-Za-z_][A-Za-z0-9_.-]*|\S", expr)
        pos = 0

        def peek() -> str | None:
            return tokens[pos] if pos < len(tokens) else None

        def take() -> str:
            nonlocal pos
            if pos >= len(tokens):
                raise ValueError(f"unexpected end of expression: {expr!r}")
            pos += 1
            return tokens[pos - 1]

        def primary() -> object:
            tok = take()
            if tok == "(":
                value = either()
                if take() != ")":
                    raise ValueError(f"missing ')' in expression: {expr!r}")
                return value
            if tok == "!":
                return not truthy(primary())
            if tok.startswith("'"):
                return tok[1:-1].replace("''", "'")
            if tok in ("true", "false"):
                return tok == "true"
            if tok == "null":
                return None
            if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_.-]*", tok) and peek() != "(":
                return ctx.get(tok)  # An unknown property is null, as on GitHub.
            raise ValueError(f"this test cannot evaluate {tok!r} in expression: {expr!r}")

        def both() -> object:
            value = primary()
            while peek() == "&&":
                take()
                right = primary()
                value = right if truthy(value) else value
            return value

        def either() -> object:
            value = both()
            while peek() == "||":
                take()
                right = both()
                value = value if truthy(value) else right
            return value

        value = either()
        if pos != len(tokens):
            raise ValueError(f"this test cannot evaluate {tokens[pos]!r} in expression: {expr!r}")
        return value

    return re.sub(r"\$\{\{(.*?)\}\}", lambda m: render(evaluate(m.group(1))), template)


def wf_job(name: str) -> str:
    m = re.search(rf"^  {re.escape(name)}:\n((?:(?:    .*)?\n)+)", wf_text, re.M)
    return m.group(1) if m else ""


def wf_step(job: str, first_line: str) -> str:
    m = re.search(rf"^      - {re.escape(first_line)}\n((?:(?:        .*)?\n)*)", job, re.M)
    return m.group(1) if m else ""


def wf_env(block: str, indent: int) -> dict[str, str]:
    """The `NAME: value` lines of the `env:` mapping that starts at `indent` spaces."""
    pad = " " * indent
    m = re.search(rf"^{pad}env:\n((?:{pad}  .*\n)+)", block, re.M)
    env: dict[str, str] = {}
    for line in m.group(1).splitlines() if m else []:
        name, sep, value = line.strip().partition(": ")
        if sep and not name.startswith("#"):
            env[name] = value.strip().strip('"')
    return env


def wf_cache_keys(step: str) -> list[str]:
    """A cache step's `key:` followed by its `restore-keys:`, in the order GitHub tries them."""
    key = re.search(r"^          key: (.+)$", step, re.M)
    more = re.search(r"^          restore-keys: \|\n((?:            .*\n)+)", step, re.M)
    keys = [key.group(1).strip()] if key else []
    return keys + [line.strip() for line in (more.group(1).splitlines() if more else []) if line.strip()]


def wf_ctx(play: bool = False, e2e: bool = False, id_suffix: str = "", app_label: str = "") -> dict[str, object]:
    return {
        "inputs.play": play,
        "inputs.e2e": e2e,
        "inputs.aab": False,
        "inputs.id_suffix": id_suffix,
        "inputs.app_label": app_label,
        "matrix.target": "aarch64",
        "matrix.triple": "aarch64-linux-android",
        "matrix.primary": True,
        "steps.ndk.outputs.version": "29.0.14206865",
        "needs.prepare.outputs.deps-hash": "0123abcd",
        "needs.prepare.outputs.build-targets": "aarch64",
    }


rust_job = wf_job("rust")
rust_build_env = wf_env(wf_step(rust_job, "id: build"), 8)
apk_build_env = wf_env(wf_step(wf_job("apk"), "id: build"), 8)
rust_job_env = wf_env(rust_job, 4)
rust_restore_keys = wf_cache_keys(wf_step(rust_job, "name: Restore Cargo cache"))
rust_save_keys = wf_cache_keys(wf_step(rust_job, "name: Save Cargo cache"))

check(
    "tauri-android.yml text: the rust and package build steps and the rust job's cache keys are found",
    rust_build_env.get("BRULION_ANDROID_STAGE") == "rust"
    and apk_build_env.get("BRULION_ANDROID_STAGE") == "package"
    and "CACHE_PREFIX" in rust_job_env
    and len(rust_restore_keys) > 1
    and len(rust_save_keys) == 1,
)
if yaml is not None:
    yaml_rust_steps = wf_doc["jobs"]["rust"]["steps"]
    yaml_rust_build = next(s for s in yaml_rust_steps if s.get("id") == "build")
    yaml_restore = next(s for s in yaml_rust_steps if s.get("name") == "Restore Cargo cache")["with"]
    yaml_save = next(s for s in yaml_rust_steps if s.get("name") == "Save Cargo cache")["with"]
    check(
        "tauri-android.yml text: what this test reads of the rust job is what PyYAML reads",
        rust_build_env == {k: str(v) for k, v in yaml_rust_build.get("env", {}).items()}
        and rust_job_env == {k: str(v) for k, v in wf_doc["jobs"]["rust"].get("env", {}).items()}
        and rust_restore_keys == [yaml_restore["key"], *yaml_restore["restore-keys"].splitlines()]
        and rust_save_keys == [yaml_save["key"]],
    )

check(
    "tauri-android.yml rust stage passes BRULION_ANDROID_PLAY from the play input",
    "inputs.play" in rust_build_env.get("BRULION_ANDROID_PLAY", ""),
)


def stage_env(step_env: dict[str, str], ctx: dict[str, object]) -> dict[str, str]:
    return {k: gha_eval(v, ctx) for k, v in step_env.items() if k.startswith("BRULION_")}


def resolve_stage(env: dict[str, str]) -> tuple[int, dict[str, str], str]:
    res = run_build_fn(
        'APP_IDENTIFIER="io.github.januszbit.brulion"\n'
        'APP_PRODUCT_NAME="Brulion"\n'
        'resolve_flavor_config\n'
        'printf "PLAY_MODE=%s\\nEXPECTED_PACKAGE_ID=%s\\nEFFECTIVE_LABEL=%s\\n" '
        '"$PLAY_MODE" "$EXPECTED_PACKAGE_ID" "$EFFECTIVE_LABEL"\n'
        # What the Cargo build, a child process, sees.
        'bash -c \'printf "UPDATE_CHECK=%s\\n" "${BRULION_UPDATE_CHECK-<unset>}"\'\n',
        env_extra=env,
    )
    parsed: dict[str, str] = {}
    if res.returncode == 0:
        for line in res.stdout.splitlines():
            k, _, v = line.partition("=")
            parsed[k] = v
    return res.returncode, parsed, res.stderr


def resolved(play_mode: str, package: str, label: str, update_check: str) -> dict[str, str]:
    return {"PLAY_MODE": play_mode, "EXPECTED_PACKAGE_ID": package, "EFFECTIVE_LABEL": label, "UPDATE_CHECK": update_check}


try:
    for desc, ctx, want in (
        ("play=false", wf_ctx(), resolved("0", "io.github.januszbit.brulion", "", "<unset>")),
        ("play=true", wf_ctx(play=True), resolved("1", "io.github.januszbit.brulion.play", "Brulion", "0")),
        (
            "play=true id_suffix=.play app_label=Brulion",
            wf_ctx(play=True, id_suffix=".play", app_label="Brulion"),
            resolved("1", "io.github.januszbit.brulion.play", "Brulion", "0"),
        ),
        (
            "play=false id_suffix=.dev",
            wf_ctx(id_suffix=".dev"),
            resolved("0", "io.github.januszbit.brulion.dev", "Brulion Dev", "<unset>"),
        ),
        (
            "play=false id_suffix=.dev app_label='Brulion Żółć'",
            wf_ctx(id_suffix=".dev", app_label="Brulion Żółć"),
            resolved("0", "io.github.januszbit.brulion.dev", "Brulion Żółć", "<unset>"),
        ),
        ("e2e=true", wf_ctx(e2e=True), resolved("0", "io.github.januszbit.brulion", "", "<unset>")),
    ):
        rc, got, err = resolve_stage(stage_env(rust_build_env, ctx))
        check(
            f"tauri-android.yml rust stage env ({desc}) resolves play mode {want['PLAY_MODE']}, "
            f"{want['EXPECTED_PACKAGE_ID']} and BRULION_UPDATE_CHECK {want['UPDATE_CHECK']} for the Cargo build",
            rc == 0 and got == want,
        )
        check(
            f"tauri-android.yml rust stage env ({desc}) resolves the flavor the package stage resolves",
            (rc, got) == resolve_stage(stage_env(apk_build_env, ctx))[:2],
        )
    rc, _, err = resolve_stage(stage_env(rust_build_env, wf_ctx(play=True, id_suffix=".dev")))
    check(
        "tauri-android.yml rust stage env (play=true id_suffix=.dev) is refused before anything is compiled",
        rc != 0 and ".play" in err,
    )

    def cache_keys(play: bool, e2e: bool) -> tuple[str, list[str]]:
        """The key a build saves its Cargo cache under and the keys (prefixes) it restores from."""
        ctx = wf_ctx(play=play, e2e=e2e)
        ctx.update({f"env.{k}": gha_eval(v, ctx) for k, v in rust_job_env.items()})
        return gha_eval(rust_save_keys[0], ctx), [gha_eval(k, ctx) for k in rust_restore_keys]

    def may_restore(reader: tuple[str, list[str]], writer: tuple[str, list[str]]) -> bool:
        return any(writer[0].startswith(prefix) for prefix in reader[1])

    release_cache = cache_keys(play=False, e2e=False)
    e2e_cache = cache_keys(play=False, e2e=True)
    play_cache = cache_keys(play=True, e2e=False)
    check(
        "tauri-android.yml rust job restores the Cargo cache it saves, for release, E2E and Play builds",
        all(c[0] == c[1][0] and "aarch64" in c[0] and may_restore(c, c) for c in (release_cache, e2e_cache, play_cache)),
    )
    check(
        "tauri-android.yml rust job saves release, E2E and Play Cargo caches under three different keys",
        len({release_cache[0], e2e_cache[0], play_cache[0]}) == 3,
    )
    check(
        "tauri-android.yml rust job: an E2E build may fall back to the release Cargo cache (the check below is not idle)",
        may_restore(e2e_cache, release_cache),
    )
    check(
        "tauri-android.yml rust job: a Play build restores no Cargo cache of a release or E2E build",
        not may_restore(play_cache, release_cache) and not may_restore(play_cache, e2e_cache),
    )
    check(
        "tauri-android.yml rust job: no release or E2E build restores the Cargo cache of a Play build",
        not may_restore(release_cache, play_cache) and not may_restore(e2e_cache, play_cache),
    )
except (ValueError, IndexError) as exc:
    check(f"tauri-android.yml rust stage env and cache keys can be evaluated ({exc})", False)

sys.exit(1 if failures else 0)
PY
