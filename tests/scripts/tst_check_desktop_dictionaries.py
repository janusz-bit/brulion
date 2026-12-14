#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Unit tests for scripts/check-desktop-dictionaries.py.

Uses only Python's standard library (zero external binaries required): constructs synthetic
`.deb`, `.rpm`, `.AppImage`, `.dmg` (via a mock `hdiutil`), Windows NSIS `.exe` (via a mock
`7z`), Windows `.msi` (via a mock `msiextract`), and Windows portable `.zip` fixtures, plus
tests `bundled_dictionary_dirs` parity with `rust/crates/brulion-spell/src/dictionaries.rs`.

Usage: tests/scripts/tst_check_desktop_dictionaries.py [repository root]
"""
from __future__ import annotations

import gzip
import importlib.util
import io
import os
import pathlib
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile

ROOT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).resolve().parents[2])
SCRIPT = ROOT / "scripts" / "check-desktop-dictionaries.py"
SOURCE_DIR = ROOT / "src-tauri" / "resources" / "dictionaries"

failed = 0


def expect(what: str, ok: object, detail: str = "") -> None:
    global failed
    if ok:
        print(f"PASS   : {what}")
    else:
        suffix = f" ({detail})" if detail else ""
        print(f"FAIL!  : {what}{suffix}")
        failed += 1


if not SCRIPT.is_file():
    print(f"FAIL!  : helper script exists at {SCRIPT}")
    sys.exit(1)

spec = importlib.util.spec_from_file_location("check_desktop_dictionaries", SCRIPT)
assert spec is not None and spec.loader is not None
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)


# --- Fixture builders --------------------------------------------------------------------------------


SAMPLE_DICTIONARY_BYTES: dict[str, bytes] = {
    "en_US.aff": b"SET UTF-8\n",
    "en_US.dic": b"2\ncolor\nreceive\n",
    "pl_PL.aff": b"SET ISO8859-2\n",
    "pl_PL.dic": b"2\nza\xbf\xf3\xb3\xe6\nja\xbc\xf1\n",
    "de_DE.aff": b"SET ISO8859-1\n",
    "de_DE.dic": b"2\nStra\xdfe\nGr\xfc\xdfe\n",
    "README.md": b"# Dictionaries\n",
    "README_en_US.txt": b"SCOWL en_US\n",
    "README_pl_PL.txt": b"sjp.pl pl_PL\n",
    "README_de_DE.txt": b"igerman98 de_DE\n",
    "Copyright_de_DE.txt": b"Copyright igerman98\n",
    "COPYING_GPLv2": b"GNU GPL v2\n",
    "COPYING_GPLv3": b"GNU GPL v3\n",
}


def make_source_dir(base: pathlib.Path) -> pathlib.Path:
    src = base / "source-dictionaries"
    src.mkdir(parents=True, exist_ok=True)
    for name, payload in SAMPLE_DICTIONARY_BYTES.items():
        (src / name).write_bytes(payload)
    return src


def populate_tree(root: pathlib.Path, files: dict[str, bytes]) -> None:
    for rel, payload in files.items():
        dest = root / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(payload)


def linux_files(
    *,
    dict_dir: str = "usr/lib/Brulion/dictionaries",
    drop: set[str] | None = None,
    overrides: dict[str, bytes] | None = None,
    include_exe: bool = True,
) -> dict[str, bytes]:
    drop = drop or set()
    overrides = overrides or {}
    out: dict[str, bytes] = {}
    if include_exe:
        out["usr/bin/brulion"] = b"\x7fELFfake-brulion-binary"
    for name, payload in SAMPLE_DICTIONARY_BYTES.items():
        if name in drop:
            continue
        out[f"{dict_dir}/{name}"] = overrides.get(name, payload)
    return out


def macos_files(
    *,
    dict_dir: str = "Brulion.app/Contents/Resources/dictionaries",
    drop: set[str] | None = None,
    overrides: dict[str, bytes] | None = None,
    include_exe: bool = True,
) -> dict[str, bytes]:
    drop = drop or set()
    overrides = overrides or {}
    out: dict[str, bytes] = {}
    if include_exe:
        out["Brulion.app/Contents/MacOS/brulion"] = b"\xcf\xfa\xed\xfefake-macho"
    for name, payload in SAMPLE_DICTIONARY_BYTES.items():
        if name in drop:
            continue
        out[f"{dict_dir}/{name}"] = overrides.get(name, payload)
    return out


def windows_files(
    *,
    exe_path: str = "brulion.exe",
    dict_dir: str = "dictionaries",
    drop: set[str] | None = None,
    overrides: dict[str, bytes] | None = None,
    include_exe: bool = True,
) -> dict[str, bytes]:
    drop = drop or set()
    overrides = overrides or {}
    out: dict[str, bytes] = {}
    if include_exe:
        out[exe_path] = b"MZfake-pe-binary"
    for name, payload in SAMPLE_DICTIONARY_BYTES.items():
        if name in drop:
            continue
        out[f"{dict_dir}/{name}"] = overrides.get(name, payload)
    return out


def build_deb(dest: pathlib.Path, files: dict[str, bytes]) -> pathlib.Path:
    """Create a real `.deb` (ar archive with debian-binary, control.tar.gz, data.tar.gz)."""

    def ar_entry(name: str, data: bytes) -> bytes:
        hdr = (
            f"{name:<16}"
            f"{0:<12}"
            f"{0:<6}"
            f"{0:<6}"
            f"{'100644':<8}"
            f"{len(data):<10}"
            "`\n"
        ).encode("ascii")
        assert len(hdr) == 60
        pad = b"\n" if len(data) % 2 == 1 else b""
        return hdr + data + pad

    control_buf = io.BytesIO()
    with tarfile.open(fileobj=control_buf, mode="w:gz") as tf:
        ctl = b"Package: brulion\nVersion: 0.48.0\nArchitecture: amd64\n"
        ti = tarfile.TarInfo("control")
        ti.size = len(ctl)
        tf.addfile(ti, io.BytesIO(ctl))

    data_buf = io.BytesIO()
    with tarfile.open(fileobj=data_buf, mode="w:gz") as tf:
        for rel, payload in sorted(files.items()):
            ti = tarfile.TarInfo(f"./{rel}")
            ti.size = len(payload)
            ti.mode = 0o755 if rel.endswith("/brulion") else 0o644
            tf.addfile(ti, io.BytesIO(payload))

    dest.parent.mkdir(parents=True, exist_ok=True)
    with dest.open("wb") as fh:
        fh.write(b"!<arch>\n")
        fh.write(ar_entry("debian-binary", b"2.0\n"))
        fh.write(ar_entry("control.tar.gz", control_buf.getvalue()))
        fh.write(ar_entry("data.tar.gz", data_buf.getvalue()))
    return dest


def build_rpm(dest: pathlib.Path, files: dict[str, bytes]) -> pathlib.Path:
    """Create a minimal RPM v3 binary package with a gzip-compressed SVR4 newc CPIO payload."""

    def cpio_entry(name: str, mode: int, data: bytes) -> bytes:
        name_bytes = name.encode("utf-8") + b"\x00"
        hdr = (
            "070701"
            f"{0:08x}"  # ino
            f"{mode:08x}"  # mode
            f"{0:08x}"  # uid
            f"{0:08x}"  # gid
            f"{1:08x}"  # nlink
            f"{0:08x}"  # mtime
            f"{len(data):08x}"  # filesize
            f"{0:08x}"  # devmajor
            f"{0:08x}"  # devminor
            f"{0:08x}"  # rdevmajor
            f"{0:08x}"  # rdevminor
            f"{len(name_bytes):08x}"  # namesize
            f"{0:08x}"  # check
        ).encode("ascii")
        assert len(hdr) == 110
        name_pad = b"\x00" * ((4 - ((110 + len(name_bytes)) % 4)) % 4)
        data_pad = b"\x00" * ((4 - (len(data) % 4)) % 4)
        return hdr + name_bytes + name_pad + data + data_pad

    cpio = bytearray()
    for rel, payload in sorted(files.items()):
        mode = stat.S_IFREG | (0o755 if rel.endswith("/brulion") else 0o644)
        cpio.extend(cpio_entry(f"./{rel}", mode, payload))
    cpio.extend(cpio_entry("TRAILER!!!", 0, b""))

    payload_gz = gzip.compress(bytes(cpio))
    lead = b"\xed\xab\xee\xdb" + bytes([3, 0]) + b"\x00" * 90
    empty_hdr = b"\x8e\xad\xe8\x01\x00\x00\x00\x00" + struct.pack(">II", 0, 0)
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_bytes(lead + empty_hdr + empty_hdr + payload_gz)
    return dest


def build_zip(dest: pathlib.Path, files: dict[str, bytes]) -> pathlib.Path:
    dest.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(dest, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for rel, payload in sorted(files.items()):
            zf.writestr(rel, payload)
    return dest


def build_fake_appimage(dest: pathlib.Path, tree_dir: pathlib.Path, *, fail: bool = False) -> pathlib.Path:
    """Executable shell script implementing `--appimage-extract` by copying `tree_dir` to `squashfs-root`."""
    dest.parent.mkdir(parents=True, exist_ok=True)
    if fail:
        script = "#!/bin/sh\necho 'simulated extract failure' >&2\nexit 1\n"
    else:
        script = (
            "#!/bin/sh\n"
            "set -eu\n"
            'if [ "${1:-}" != "--appimage-extract" ]; then\n'
            '  echo "unexpected args: $*" >&2\n'
            "  exit 2\n"
            "fi\n"
            f'cp -R "{tree_dir}" ./squashfs-root\n'
        )
    dest.write_text(script, encoding="utf-8")
    dest.chmod(0o755)
    return dest


def write_mock_hdiutil(bin_dir: pathlib.Path, log_file: pathlib.Path) -> None:
    """Mock macOS `hdiutil` that copies a DMG's backing directory into `-mountpoint` and logs attach/detach."""
    script = f"""#!/usr/bin/env python3
import pathlib, shutil, sys

log = pathlib.Path({str(log_file)!r})
args = sys.argv[1:]
cmd = args[0] if args else ""
with log.open("a", encoding="utf-8") as fh:
    fh.write(" ".join(args) + "\\n")

if cmd == "attach":
    mount = pathlib.Path(args[args.index("-mountpoint") + 1])
    dmg = pathlib.Path(args[-1])
    src = pathlib.Path(dmg.read_text(encoding="utf-8").strip())
    for item in src.iterdir():
        dest = mount / item.name
        if item.is_dir():
            shutil.copytree(item, dest)
        else:
            shutil.copy2(item, dest)
    plist = (
        '<?xml version="1.0" encoding="UTF-8"?>\\n'
        '<plist version="1.0"><dict><key>system-entities</key><array>'
        '<dict><key>dev-entry</key><string>/dev/disk99</string></dict>'
        '<dict><key>dev-entry</key><string>/dev/disk99s1</string>'
        f'<key>mount-point</key><string>{{mount}}</string></dict>'
        '</array></dict></plist>\\n'
    )
    sys.stdout.write(plist)
    sys.exit(0)
elif cmd == "detach":
    sys.exit(0)
else:
    sys.exit(2)
"""
    path = bin_dir / "hdiutil"
    path.write_text(script, encoding="utf-8")
    path.chmod(0o755)


def write_mock_7z(bin_dir: pathlib.Path) -> None:
    """Mock `7z` supporting `x -y -o<dir> <archive>` where `<archive>` holds the backing tree path."""
    script = """#!/usr/bin/env python3
import pathlib, shutil, sys

args = sys.argv[1:]
if not args or args[0] != "x":
    sys.exit(2)
out_dir = None
for a in args[1:]:
    if a.startswith("-o"):
        out_dir = pathlib.Path(a[2:])
archive = pathlib.Path(args[-1])
assert out_dir is not None
src = pathlib.Path(archive.read_text(encoding="utf-8").strip())
for item in src.iterdir():
    dest = out_dir / item.name
    if item.is_dir():
        shutil.copytree(item, dest, dirs_exist_ok=True)
    else:
        shutil.copy2(item, dest)
sys.exit(0)
"""
    path = bin_dir / "7z"
    path.write_text(script, encoding="utf-8")
    path.chmod(0o755)


def write_mock_msiextract(bin_dir: pathlib.Path) -> None:
    """Mock `msiextract -C <dir> <msi>` where `<msi>` holds the backing tree path."""
    script = """#!/usr/bin/env python3
import pathlib, shutil, sys

args = sys.argv[1:]
out_dir = pathlib.Path(args[args.index("-C") + 1])
msi = pathlib.Path(args[-1])
src = pathlib.Path(msi.read_text(encoding="utf-8").strip())
for item in src.iterdir():
    dest = out_dir / item.name
    if item.is_dir():
        shutil.copytree(item, dest, dirs_exist_ok=True)
    else:
        shutil.copy2(item, dest)
sys.exit(0)
"""
    path = bin_dir / "msiextract"
    path.write_text(script, encoding="utf-8")
    path.chmod(0o755)


def run_cli(args: list[str], *, extra_path: pathlib.Path | None = None) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    if extra_path is not None:
        env["PATH"] = f"{extra_path}{os.pathsep}{env.get('PATH', '')}"
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args],
        capture_output=True,
        text=True,
        env=env,
        check=False,
    )


# --- 1. bundled_dictionary_dirs parity with rust/crates/brulion-spell/tests/bundled_dictionaries.rs --

expect(
    "bundled_dictionary_dirs matches Rust order and Polish path handling",
    checker.bundled_dictionary_dirs("/opt/Zażółć gęślą jaźń/bin")
    == [
        "/opt/Zażółć gęślą jaźń/bin/dictionaries",
        "/opt/Zażółć gęślą jaźń/bin/resources/dictionaries",
        "/opt/Zażółć gęślą jaźń/Resources/dictionaries",
        "/opt/Zażółć gęślą jaźń/lib/Brulion/dictionaries",
        "/opt/Zażółć gęślą jaźń/lib/brulion/dictionaries",
        "/opt/Zażółć gęślą jaźń/share/brulion/dictionaries",
    ],
)
expect("bundled_dictionary_dirs('') is empty", checker.bundled_dictionary_dirs("") == [])
expect(
    "bundled_dictionary_dirs('/') lists only child folders",
    checker.bundled_dictionary_dirs("/") == ["/dictionaries", "/resources/dictionaries"],
)
expect(
    "bundled_dictionary_dirs('.') includes 'dictionaries'",
    checker.bundled_dictionary_dirs(".") == ["dictionaries", "resources/dictionaries"],
)
expect(
    "bundled_dictionary_dirs('usr/bin') includes 'usr/lib/Brulion/dictionaries'",
    "usr/lib/Brulion/dictionaries" in checker.bundled_dictionary_dirs("usr/bin"),
)
expect(
    "bundled_dictionary_dirs('Brulion.app/Contents/MacOS') includes 'Brulion.app/Contents/Resources/dictionaries'",
    "Brulion.app/Contents/Resources/dictionaries"
    in checker.bundled_dictionary_dirs("Brulion.app/Contents/MacOS"),
)

# --- 2. Shipped source directory sanity check --------------------------------------------------------

expect(
    "repository src-tauri/resources/dictionaries has all required files (non-empty)",
    SOURCE_DIR.is_dir()
    and all((SOURCE_DIR / name).is_file() and (SOURCE_DIR / name).stat().st_size > 0 for name in checker.REQUIRED_FILES),
)

# --- 3. Synthetic package tests (valid + missing + empty + misplaced + size mismatch) ----------------

with tempfile.TemporaryDirectory(prefix="tst-check-desktop-dicts-") as tmp_str:
    tmp = pathlib.Path(tmp_str)
    src_dir = make_source_dir(tmp)
    mock_bin = tmp / "mock-bin"
    mock_bin.mkdir()
    hdiutil_log = tmp / "hdiutil.log"
    write_mock_hdiutil(mock_bin, hdiutil_log)
    write_mock_7z(mock_bin)
    write_mock_msiextract(mock_bin)

    # --- Linux .deb ---
    deb_ok = build_deb(tmp / "deb-ok" / "Brulion_0.48.0_amd64.deb", linux_files())
    res = run_cli(["--source-dir", str(src_dir), str(deb_ok)])
    expect(".deb valid passes", res.returncode == 0, res.stderr or res.stdout)

    deb_missing = build_deb(tmp / "deb-missing" / "Brulion.deb", linux_files(drop={"pl_PL.dic"}))
    res = run_cli(["--source-dir", str(src_dir), str(deb_missing)])
    expect(
        ".deb missing pl_PL.dic fails and names the missing path",
        res.returncode != 0 and "usr/lib/Brulion/dictionaries/pl_PL.dic" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    deb_empty = build_deb(tmp / "deb-empty" / "Brulion.deb", linux_files(overrides={"de_DE.aff": b""}))
    res = run_cli(["--source-dir", str(src_dir), str(deb_empty)])
    expect(
        ".deb with 0-byte de_DE.aff fails",
        res.returncode != 0 and "empty" in (res.stderr + res.stdout).lower() and "de_DE.aff" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    deb_wrong_dir = build_deb(
        tmp / "deb-wrong-dir" / "Brulion.deb",
        linux_files(dict_dir="usr/lib/Brulion/resources/dictionaries"),
    )
    res = run_cli(["--source-dir", str(src_dir), str(deb_wrong_dir)])
    expect(
        ".deb with misplaced dictionaries fails and reports where they landed",
        res.returncode != 0
        and "usr/lib/Brulion/dictionaries/en_US.aff" in (res.stderr + res.stdout)
        and "usr/lib/Brulion/resources/dictionaries/en_US.aff" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    deb_size_mismatch = build_deb(
        tmp / "deb-size" / "Brulion.deb",
        linux_files(overrides={"en_US.dic": b"truncated"}),
    )
    res = run_cli(["--source-dir", str(src_dir), str(deb_size_mismatch)])
    expect(
        ".deb with size mismatch against --source-dir fails",
        res.returncode != 0 and "size mismatch" in (res.stderr + res.stdout).lower(),
        res.stderr or res.stdout,
    )

    deb_no_exe = build_deb(tmp / "deb-no-exe" / "Brulion.deb", linux_files(include_exe=False))
    res = run_cli([str(deb_no_exe)])
    expect(
        ".deb missing usr/bin/brulion fails",
        res.returncode != 0 and "usr/bin/brulion" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    # --- Linux .rpm ---
    rpm_ok = build_rpm(tmp / "rpm-ok" / "Brulion-0.48.0-1.x86_64.rpm", linux_files())
    res = run_cli(["--source-dir", str(src_dir), str(rpm_ok)])
    expect(".rpm valid passes", res.returncode == 0, res.stderr or res.stdout)

    rpm_missing = build_rpm(tmp / "rpm-missing" / "Brulion.rpm", linux_files(drop={"pl_PL.dic"}))
    res = run_cli(["--source-dir", str(src_dir), str(rpm_missing)])
    expect(
        ".rpm missing pl_PL.dic fails",
        res.returncode != 0 and "usr/lib/Brulion/dictionaries/pl_PL.dic" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    rpm_wrong_dir = build_rpm(
        tmp / "rpm-wrong" / "Brulion.rpm",
        linux_files(dict_dir="usr/share/Brulion/dictionaries"),
    )
    res = run_cli([str(rpm_wrong_dir)])
    expect(
        ".rpm with wrong-cased usr/share/Brulion/dictionaries fails",
        res.returncode != 0 and "usr/lib/Brulion/dictionaries" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    # --- Linux .AppImage ---
    ai_ok_tree = tmp / "ai-ok-tree"
    populate_tree(ai_ok_tree, linux_files())
    ai_ok = build_fake_appimage(tmp / "ai-ok" / "Brulion_0.48.0_amd64.AppImage", ai_ok_tree)
    res = run_cli(["--source-dir", str(src_dir), str(ai_ok)])
    expect(".AppImage valid passes via --appimage-extract", res.returncode == 0, res.stderr or res.stdout)

    ai_bad_tree = tmp / "ai-bad-tree"
    populate_tree(ai_bad_tree, linux_files(drop={"pl_PL.dic"}))
    ai_bad = build_fake_appimage(tmp / "ai-bad" / "Brulion.AppImage", ai_bad_tree)
    res = run_cli([str(ai_bad)])
    expect(
        ".AppImage missing pl_PL.dic fails",
        res.returncode != 0 and "usr/lib/Brulion/dictionaries/pl_PL.dic" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    ai_fail = build_fake_appimage(tmp / "ai-fail" / "Broken.AppImage", ai_ok_tree, fail=True)
    res = run_cli([str(ai_fail)])
    expect(".AppImage extraction error fails cleanly", res.returncode != 0, res.stderr or res.stdout)

    # --- macOS .dmg (with mock hdiutil verifying detach ALWAYS runs) ---
    dmg_ok_tree = tmp / "dmg-ok-tree"
    populate_tree(dmg_ok_tree, macos_files())
    dmg_ok = tmp / "dmg-ok" / "Brulion_0.48.0_aarch64.dmg"
    dmg_ok.parent.mkdir(parents=True, exist_ok=True)
    dmg_ok.write_text(str(dmg_ok_tree), encoding="utf-8")
    hdiutil_log.write_text("", encoding="utf-8")
    res = run_cli(["--source-dir", str(src_dir), str(dmg_ok)], extra_path=mock_bin)
    log_lines = hdiutil_log.read_text(encoding="utf-8").splitlines()
    expect(".dmg valid passes via hdiutil", res.returncode == 0, res.stderr or res.stdout)
    expect(
        ".dmg cleanly detaches after passing",
        any(line.startswith("attach ") for line in log_lines)
        and any(line.startswith("detach ") for line in log_lines),
        str(log_lines),
    )

    dmg_bad_tree = tmp / "dmg-bad-tree"
    populate_tree(dmg_bad_tree, macos_files(dict_dir="Brulion.app/Contents/MacOS/Resources/dictionaries"))
    dmg_bad = tmp / "dmg-bad" / "Brulion_bad.dmg"
    dmg_bad.parent.mkdir(parents=True, exist_ok=True)
    dmg_bad.write_text(str(dmg_bad_tree), encoding="utf-8")
    hdiutil_log.write_text("", encoding="utf-8")
    res = run_cli([str(dmg_bad)], extra_path=mock_bin)
    log_lines = hdiutil_log.read_text(encoding="utf-8").splitlines()
    expect(
        ".dmg with misplaced dictionaries fails",
        res.returncode != 0 and "Brulion.app/Contents/Resources/dictionaries/en_US.aff" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )
    expect(
        ".dmg ALWAYS detaches even when verification fails",
        any(line.startswith("detach ") for line in log_lines),
        str(log_lines),
    )

    # --- Windows NSIS .exe (mock 7z) ---
    nsis_ok_tree = tmp / "nsis-ok-tree"
    populate_tree(nsis_ok_tree, windows_files())
    nsis_ok = tmp / "nsis-ok" / "Brulion_0.48.0_x64-setup.exe"
    nsis_ok.parent.mkdir(parents=True, exist_ok=True)
    nsis_ok.write_text(str(nsis_ok_tree), encoding="utf-8")
    res = run_cli(["--source-dir", str(src_dir), str(nsis_ok)], extra_path=mock_bin)
    expect("NSIS .exe valid passes", res.returncode == 0, res.stderr or res.stdout)

    nsis_wrong_tree = tmp / "nsis-wrong-tree"
    populate_tree(nsis_wrong_tree, windows_files(dict_dir="resources/dictionaries"))
    nsis_wrong = tmp / "nsis-wrong" / "Brulion-setup.exe"
    nsis_wrong.parent.mkdir(parents=True, exist_ok=True)
    nsis_wrong.write_text(str(nsis_wrong_tree), encoding="utf-8")
    res = run_cli([str(nsis_wrong)], extra_path=mock_bin)
    expect(
        "NSIS .exe with misplaced resources/dictionaries fails strict dictionaries/ check",
        res.returncode != 0 and "dictionaries/en_US.aff" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    # --- Windows MSI .msi (mock msiextract) ---
    msi_ok_tree = tmp / "msi-ok-tree"
    populate_tree(
        msi_ok_tree,
        windows_files(exe_path="PFiles/Brulion/brulion.exe", dict_dir="PFiles/Brulion/dictionaries"),
    )
    msi_ok = tmp / "msi-ok" / "Brulion_0.48.0_x64_en-US.msi"
    msi_ok.parent.mkdir(parents=True, exist_ok=True)
    msi_ok.write_text(str(msi_ok_tree), encoding="utf-8")
    res = run_cli(["--source-dir", str(src_dir), str(msi_ok)], extra_path=mock_bin)
    expect("MSI .msi valid passes", res.returncode == 0, res.stderr or res.stdout)

    msi_wrong_tree = tmp / "msi-wrong-tree"
    populate_tree(
        msi_wrong_tree,
        windows_files(exe_path="PFiles/Brulion/brulion.exe", dict_dir="PFiles/dictionaries"),
    )
    msi_wrong = tmp / "msi-wrong" / "Brulion.msi"
    msi_wrong.parent.mkdir(parents=True, exist_ok=True)
    msi_wrong.write_text(str(msi_wrong_tree), encoding="utf-8")
    res = run_cli([str(msi_wrong)], extra_path=mock_bin)
    expect(
        "MSI .msi with dictionaries outside Brulion install folder fails",
        res.returncode != 0 and "PFiles/Brulion/dictionaries/en_US.aff" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    # --- Windows portable .zip ---
    zip_ok = build_zip(tmp / "zip-ok" / "brulion-0.48.0-windows-x86_64-tauri.zip", windows_files())
    res = run_cli(["--source-dir", str(src_dir), str(zip_ok)])
    expect("Windows portable .zip valid passes", res.returncode == 0, res.stderr or res.stdout)

    zip_exe_only = build_zip(
        tmp / "zip-only-exe" / "brulion-0.48.0-windows-x86_64-tauri.zip",
        {"brulion.exe": b"MZfake-pe-binary"},
    )
    res = run_cli([str(zip_exe_only)])
    expect(
        "Windows portable .zip containing only brulion.exe fails",
        res.returncode != 0 and "dictionaries/pl_PL.dic" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    # --- Directory mode (--dir + --platform) ---
    linux_dist = tmp / "dist-linux"
    build_deb(linux_dist / "Brulion_0.48.0_amd64.deb", linux_files())
    build_rpm(linux_dist / "Brulion-0.48.0-1.x86_64.rpm", linux_files())
    build_fake_appimage(linux_dist / "Brulion_0.48.0_amd64.AppImage", ai_ok_tree)
    res = run_cli(["--dir", str(linux_dist), "--platform", "linux", "--source-dir", str(src_dir)])
    expect("--dir --platform linux passes when .deb, .rpm, and .AppImage are all valid", res.returncode == 0, res.stderr or res.stdout)

    linux_incomplete = tmp / "dist-linux-no-rpm"
    build_deb(linux_incomplete / "Brulion_0.48.0_amd64.deb", linux_files())
    build_fake_appimage(linux_incomplete / "Brulion_0.48.0_amd64.AppImage", ai_ok_tree)
    res = run_cli(["--dir", str(linux_incomplete), "--platform", "linux"])
    expect(
        "--dir --platform linux fails when .rpm is missing",
        res.returncode != 0 and ".rpm" in (res.stderr + res.stdout),
        res.stderr or res.stdout,
    )

    win_dist = tmp / "dist-windows"
    win_dist.mkdir()
    (win_dist / "Brulion_0.48.0_x64-setup.exe").write_text(str(nsis_ok_tree), encoding="utf-8")
    (win_dist / "Brulion_0.48.0_x64_en-US.msi").write_text(str(msi_ok_tree), encoding="utf-8")
    build_zip(win_dist / "brulion-0.48.0-windows-x86_64-tauri.zip", windows_files())
    res = run_cli(
        ["--dir", str(win_dist), "--platform", "windows", "--source-dir", str(src_dir)],
        extra_path=mock_bin,
    )
    expect(
        "--dir --platform windows passes when NSIS .exe, .msi, and portable .zip are all valid",
        res.returncode == 0,
        res.stderr or res.stdout,
    )

    mac_dist = tmp / "dist-macos"
    mac_dist.mkdir()
    (mac_dist / "Brulion_0.48.0_aarch64.dmg").write_text(str(dmg_ok_tree), encoding="utf-8")
    res = run_cli(
        ["--dir", str(mac_dist), "--platform", "macos", "--source-dir", str(src_dir)],
        extra_path=mock_bin,
    )
    expect(
        "--dir --platform macos passes when .dmg is valid",
        res.returncode == 0,
        res.stderr or res.stdout,
    )

print()
if failed:
    print(f"Totals: {failed} failed")
    sys.exit(1)
print("Totals: all passed")
