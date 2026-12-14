#!/usr/bin/env bash
# tests/scripts/tst_tauri_android_helpers.sh: unit tests for scripts/tauri-android-helpers.py.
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

sys.exit(1 if failures else 0)
PY
