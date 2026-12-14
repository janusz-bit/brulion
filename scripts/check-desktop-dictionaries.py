#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Verify bundled Hunspell dictionaries inside built Tauri desktop packages.

Checks every desktop package format built by `.github/workflows/tauri-desktop.yml`:
  - Linux:   `.deb`, `.AppImage`, `.rpm`
             (`usr/bin/brulion` -> `usr/lib/Brulion/dictionaries/*`)
  - macOS:   `.dmg`
             (`Brulion.app/Contents/MacOS/brulion` ->
              `Brulion.app/Contents/Resources/dictionaries/*`)
  - Windows: NSIS `.exe`, MSI `.msi`, portable `.zip`
             (`<app_dir>/brulion.exe` -> `<app_dir>/dictionaries/*`)

Every expected dictionary folder is cross-checked against `bundled_dictionary_dirs()`
(mirroring `rust/crates/brulion-spell/src/dictionaries.rs`), and every required
`{en_US,pl_PL,de_DE}.{aff,dic}` dictionary file and companion licence notice
(`rust/crates/brulion-spell/tests/bundled_dictionaries.rs`) must be present and
non-empty (and match `--source-dir` byte sizes when `--source-dir` is given).

Stdlib-only Python 3.9+.

Usage:
  scripts/check-desktop-dictionaries.py --dir dist-desktop --platform linux|macos|windows \
      [--source-dir src-tauri/resources/dictionaries]
  scripts/check-desktop-dictionaries.py [--source-dir ...] <package> [<package> ...]
"""
from __future__ import annotations

import argparse
import bz2
import gzip
import io
import lzma
import os
import pathlib
import plistlib
import posixpath
import re
import shutil
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile

BUNDLED_DICTIONARY_FOLDER = "dictionaries"
LINUX_RESOURCE_FOLDERS: tuple[str, ...] = ("Brulion", "brulion")

REQUIRED_DICTIONARIES: tuple[str, ...] = ("en_US", "pl_PL", "de_DE")
REQUIRED_DICTIONARY_FILES: tuple[str, ...] = tuple(
    f"{name}.{ext}" for name in REQUIRED_DICTIONARIES for ext in ("aff", "dic")
)
REQUIRED_NOTICE_FILES: tuple[str, ...] = (
    "README.md",
    "README_en_US.txt",
    "README_pl_PL.txt",
    "README_de_DE.txt",
    "Copyright_de_DE.txt",
    "COPYING_GPLv2",
    "COPYING_GPLv3",
)
REQUIRED_FILES: tuple[str, ...] = REQUIRED_DICTIONARY_FILES + REQUIRED_NOTICE_FILES

PLATFORM_REQUIRED_SUFFIXES: dict[str, tuple[str, ...]] = {
    "linux": (".deb", ".appimage", ".rpm"),
    "macos": (".dmg",),
    "windows": (".exe", ".msi", ".zip"),
}

_UNSQUASHFS_LINE_RE = re.compile(
    r"^(?P<mode>[bcdlps-][rwxstST-]{9})\s+\S+\s+(?P<size>\d+)\s+\d{4}-\d{2}-\d{2}\s+\d{2}:\d{2}\s+(?P<path>.+)$"
)


def _posix_join(base: str, *parts: str) -> str:
    if base == ".":
        return posixpath.join(*parts)
    if base == "/":
        return "/" + posixpath.join(*parts)
    return posixpath.join(base, *parts)


def _parent_dir(path: str) -> str | None:
    """Parent directory matching Rust's `Path::parent()` when non-empty."""
    if path in ("", ".", "/"):
        return None
    trimmed = path.rstrip("/")
    if not trimmed or "/" not in trimmed:
        return None
    parent = posixpath.dirname(trimmed)
    return parent if parent else None


def bundled_dictionary_dirs(app_dir: str) -> list[str]:
    """Mirror of `brulion_spell::bundled_dictionary_dirs(app_dir)` in priority order."""
    if not app_dir:
        return []
    dirs: list[str] = []

    def push_unique(candidate: str) -> None:
        if candidate and candidate not in dirs:
            dirs.append(candidate)

    push_unique(_posix_join(app_dir, BUNDLED_DICTIONARY_FOLDER))
    push_unique(_posix_join(app_dir, "resources", BUNDLED_DICTIONARY_FOLDER))
    prefix = _parent_dir(app_dir)
    if prefix:
        push_unique(_posix_join(prefix, "Resources", BUNDLED_DICTIONARY_FOLDER))
        for folder in LINUX_RESOURCE_FOLDERS:
            push_unique(_posix_join(prefix, "lib", folder, BUNDLED_DICTIONARY_FOLDER))
        push_unique(_posix_join(prefix, "share", "brulion", BUNDLED_DICTIONARY_FOLDER))
    return dirs


def normalize_entry_path(raw: str) -> str:
    """Normalize an archive/filesystem entry to a clean relative POSIX path."""
    path = raw.replace("\\", "/").strip()
    while path.startswith("./") or path.startswith("/"):
        if path.startswith("./"):
            path = path[2:]
        else:
            path = path[1:]
    if not path:
        return ""
    norm = posixpath.normpath(path)
    return "" if norm == "." else norm


def collect_tree_entries(root: pathlib.Path, *, skip_suffixes: tuple[str, ...] = ()) -> dict[str, int]:
    """Walk `root` and return `{relative_posix_path: byte_size}` for regular files."""
    entries: dict[str, int] = {}
    root_resolved = root.resolve()
    for dirpath, _dirnames, filenames in os.walk(root_resolved):
        base = pathlib.Path(dirpath)
        for fname in filenames:
            full = base / fname
            if full.is_symlink():
                # Follow symlinks only if they resolve inside the unpacked package tree.
                try:
                    target = full.resolve(strict=True)
                    target.relative_to(root_resolved)
                except (OSError, ValueError):
                    continue
                if not target.is_file():
                    continue
                size = target.stat().st_size
            elif full.is_file():
                size = full.stat().st_size
            else:
                continue
            rel = normalize_entry_path(full.relative_to(root_resolved).as_posix())
            if not rel:
                continue
            if skip_suffixes and rel.lower().endswith(skip_suffixes):
                continue
            entries[rel] = size
    return entries


def load_source_sizes(source_dir: pathlib.Path) -> dict[str, int]:
    if not source_dir.is_dir():
        raise RuntimeError(f"source directory does not exist: {source_dir}")
    sizes: dict[str, int] = {}
    missing: list[str] = []
    for name in REQUIRED_FILES:
        file_path = source_dir / name
        if not file_path.is_file():
            missing.append(name)
            continue
        size = file_path.stat().st_size
        if size <= 0:
            raise RuntimeError(f"source file is empty: {file_path}")
        sizes[name] = size
    if missing:
        raise RuntimeError(
            f"source directory {source_dir} is missing required file(s): {', '.join(missing)}"
        )
    return sizes


def verify_entries(
    label: str,
    entries: dict[str, int],
    *,
    expected_exe: str | None,
    expected_dict_dir: str | None,
    exe_basename: str | None = None,
    source_sizes: dict[str, int] | None = None,
) -> list[str]:
    """Validate that `entries` carries the executable and all bundled dictionaries at the right path."""
    problems: list[str] = []

    resolved_exe: str | None = expected_exe
    if resolved_exe is None:
        if not exe_basename:
            return [f"{label}: internal error — neither expected_exe nor exe_basename was set"]
        matches = sorted(
            path
            for path in entries
            if posixpath.basename(path).lower() == exe_basename.lower()
        )
        if not matches:
            return [f"{label}: missing executable `{exe_basename}` in unpacked package"]
        if len(matches) > 1:
            return [f"{label}: expected one `{exe_basename}`, found multiple: {', '.join(matches)}"]
        resolved_exe = matches[0]
        if entries[resolved_exe] <= 0:
            problems.append(f"{label}: executable is empty (0 bytes): {resolved_exe}")
    else:
        if resolved_exe not in entries:
            problems.append(f"{label}: missing expected executable `{resolved_exe}`")
        elif entries[resolved_exe] <= 0:
            problems.append(f"{label}: executable is empty (0 bytes): {resolved_exe}")

    app_dir = posixpath.dirname(resolved_exe) or "."
    dict_dir = expected_dict_dir if expected_dict_dir is not None else _posix_join(app_dir, BUNDLED_DICTIONARY_FOLDER)

    searched_dirs = bundled_dictionary_dirs(app_dir)
    if dict_dir not in searched_dirs:
        problems.append(
            f"{label}: expected dictionary dir `{dict_dir}` is NOT searched by "
            f"bundled_dictionary_dirs({app_dir!r}) = {searched_dirs}"
        )

    for filename in REQUIRED_FILES:
        expected_path = _posix_join(dict_dir, filename)
        if expected_path not in entries:
            elsewhere = sorted(
                path
                for path in entries
                if path == filename or path.endswith(f"/{filename}")
            )
            if elsewhere:
                problems.append(
                    f"{label}: missing {expected_path} (found misplaced at: {', '.join(elsewhere)})"
                )
            else:
                problems.append(f"{label}: missing {expected_path}")
            continue
        size = entries[expected_path]
        if size <= 0:
            problems.append(f"{label}: empty file (0 bytes): {expected_path}")
            continue
        if source_sizes is not None and filename in source_sizes and size != source_sizes[filename]:
            problems.append(
                f"{label}: size mismatch for {expected_path} "
                f"(got {size} bytes, expected {source_sizes[filename]} bytes)"
            )

    return problems


# --- Package readers ---------------------------------------------------------------------------------


def _find_7z() -> str | None:
    for candidate in ("7z", "7zz"):
        found = shutil.which(candidate)
        if found:
            return found
    for win_path in (
        pathlib.Path("C:/Program Files/7-Zip/7z.exe"),
        pathlib.Path("C:/Program Files (x86)/7-Zip/7z.exe"),
    ):
        if win_path.is_file():
            return str(win_path)
    return None


def _read_tar_stream(fileobj: io.BufferedIOBase | object, mode: str) -> dict[str, int]:
    entries: dict[str, int] = {}
    with tarfile.open(fileobj=fileobj, mode=mode) as tf:  # type: ignore[arg-type]
        for member in tf:
            if not member.isfile():
                continue
            rel = normalize_entry_path(member.name)
            if rel:
                entries[rel] = member.size
    return entries


def read_deb(path: pathlib.Path) -> dict[str, int]:
    dpkg_deb = shutil.which("dpkg-deb")
    if dpkg_deb:
        proc = subprocess.Popen(
            [dpkg_deb, "--fsys-tarfile", str(path)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        assert proc.stdout is not None and proc.stderr is not None
        try:
            entries = _read_tar_stream(proc.stdout, "r|*")
        finally:
            proc.stdout.close()
        stderr = proc.stderr.read().decode("utf-8", errors="replace")
        proc.stderr.close()
        rc = proc.wait(timeout=60)
        if rc != 0:
            raise RuntimeError(f"dpkg-deb --fsys-tarfile failed ({rc}) for {path}: {stderr.strip()}")
        return entries

    # Pure-Python fallback: parse the `ar` container and inspect `data.tar*`.
    with path.open("rb") as fh:
        if fh.read(8) != b"!<arch>\n":
            raise RuntimeError(f"{path}: invalid .deb ar magic")
        while True:
            hdr = fh.read(60)
            if not hdr:
                break
            if len(hdr) != 60 or hdr[58:60] != b"`\n":
                raise RuntimeError(f"{path}: malformed ar header")
            name = hdr[:16].decode("ascii", errors="replace").strip().rstrip("/")
            size = int(hdr[48:58].decode("ascii").strip())
            if name.startswith("data.tar"):
                payload = fh.read(size)
                if name.endswith(".zst"):
                    zstd = shutil.which("zstd")
                    if not zstd:
                        raise RuntimeError(f"{path}: {name} requires dpkg-deb or zstd")
                    res = subprocess.run(
                        [zstd, "-dc"],
                        input=payload,
                        capture_output=True,
                        check=False,
                        timeout=120,
                    )
                    if res.returncode != 0:
                        raise RuntimeError(
                            f"zstd decompression failed for {path}: {res.stderr.decode('utf-8', errors='replace').strip()}"
                        )
                    return _read_tar_stream(io.BytesIO(res.stdout), "r:")
                return _read_tar_stream(io.BytesIO(payload), "r:*")
            fh.seek(size + (size % 2), os.SEEK_CUR)
    raise RuntimeError(f"{path}: no data.tar* member found in .deb archive")


def _parse_cpio_newc(stream: io.BufferedIOBase | object) -> dict[str, int]:
    entries: dict[str, int] = {}
    read_fn = stream.read  # type: ignore[attr-defined]
    while True:
        hdr = read_fn(110)
        if not hdr:
            break
        if len(hdr) != 110 or hdr[:6] not in (b"070701", b"070702"):
            raise RuntimeError(f"unexpected CPIO header magic: {hdr[:6]!r}")
        mode = int(hdr[14:22], 16)
        filesize = int(hdr[54:62], 16)
        namesize = int(hdr[94:102], 16)
        raw_name = read_fn(namesize)
        if len(raw_name) != namesize:
            raise RuntimeError("truncated CPIO filename")
        name = raw_name.rstrip(b"\x00").decode("utf-8", errors="surrogateescape")
        name_pad = (4 - ((110 + namesize) % 4)) % 4
        if name_pad:
            read_fn(name_pad)
        if name == "TRAILER!!!":
            break
        remaining = filesize
        while remaining > 0:
            chunk = read_fn(min(remaining, 65536))
            if not chunk:
                raise RuntimeError(f"truncated CPIO entry data for {name}")
            remaining -= len(chunk)
        data_pad = (4 - (filesize % 4)) % 4
        if data_pad:
            read_fn(data_pad)
        if stat.S_ISREG(mode):
            rel = normalize_entry_path(name)
            if rel:
                entries[rel] = filesize
    return entries


def _read_rpm_via_cli(path: pathlib.Path, rpm_bin: str) -> dict[str, int]:
    res = subprocess.run(
        [rpm_bin, "-qp", "--qf", "[%{FILENAMES}\t%{FILESIZES}\t%{FILEMODES:octal}\n]", str(path)],
        capture_output=True,
        text=True,
        check=False,
        timeout=60,
    )
    if res.returncode != 0:
        raise RuntimeError(f"rpm query failed ({res.returncode}) for {path}: {res.stderr.strip()}")
    entries: dict[str, int] = {}
    for line in res.stdout.splitlines():
        parts = line.split("\t")
        if len(parts) != 3:
            continue
        raw_name, size_s, mode_s = parts
        mode = int(mode_s, 8)
        if stat.S_ISREG(mode):
            rel = normalize_entry_path(raw_name)
            if rel:
                entries[rel] = int(size_s)
    return entries


def read_rpm(path: pathlib.Path) -> dict[str, int]:
    """Read an `.rpm` payload's CPIO entries directly in pure Python (with `rpm` fallback)."""
    try:
        with path.open("rb") as fh:
            lead = fh.read(96)
            if len(lead) != 96 or lead[:4] != b"\xed\xab\xee\xdb":
                raise RuntimeError(f"{path}: invalid RPM lead magic")
            # Signature header (padded to 8-byte boundary).
            sig_hdr = fh.read(16)
            if len(sig_hdr) != 16 or sig_hdr[:4] != b"\x8e\xad\xe8\x01":
                raise RuntimeError(f"{path}: invalid RPM signature header")
            nindex, hsize = struct.unpack(">II", sig_hdr[8:16])
            sig_body = 16 * nindex + hsize
            fh.seek(sig_body + ((8 - (sig_body % 8)) % 8), os.SEEK_CUR)
            # Main header (immediately followed by compressed CPIO payload).
            main_hdr = fh.read(16)
            if len(main_hdr) != 16 or main_hdr[:4] != b"\x8e\xad\xe8\x01":
                raise RuntimeError(f"{path}: invalid RPM main header")
            nindex, hsize = struct.unpack(">II", main_hdr[8:16])
            fh.seek(16 * nindex + hsize, os.SEEK_CUR)

            magic = fh.read(6)
            fh.seek(-len(magic), os.SEEK_CUR)
            if magic.startswith(b"\x1f\x8b"):
                with gzip.GzipFile(fileobj=fh) as stream:
                    return _parse_cpio_newc(stream)
            if magic.startswith(b"\xfd7zXZ\x00"):
                with lzma.LZMAFile(fh) as stream:
                    return _parse_cpio_newc(stream)
            if magic.startswith(b"BZh"):
                with bz2.BZ2File(fh) as stream:
                    return _parse_cpio_newc(stream)
            if magic.startswith(b"\x28\xb5\x2f\xfd"):
                zstd = shutil.which("zstd")
                if zstd:
                    proc = subprocess.Popen(
                        [zstd, "-dc"],
                        stdin=fh,
                        stdout=subprocess.PIPE,
                        stderr=subprocess.PIPE,
                    )
                    assert proc.stdout is not None and proc.stderr is not None
                    try:
                        entries = _parse_cpio_newc(proc.stdout)
                    finally:
                        proc.stdout.close()
                    stderr = proc.stderr.read().decode("utf-8", errors="replace")
                    proc.stderr.close()
                    rc = proc.wait(timeout=120)
                    if rc != 0:
                        raise RuntimeError(f"zstd failed on RPM payload {path}: {stderr.strip()}")
                    return entries
            raise RuntimeError(f"{path}: unsupported RPM payload compression magic {magic!r}")
    except RuntimeError:
        rpm_bin = shutil.which("rpm")
        if rpm_bin:
            return _read_rpm_via_cli(path, rpm_bin)
        raise


def _is_type2_appimage(path: pathlib.Path) -> bool:
    try:
        with path.open("rb") as fh:
            head = fh.read(12)
        return len(head) >= 11 and head[:4] == b"\x7fELF" and head[8:11] == b"AI\x02"
    except OSError:
        return False


def _has_appimage_binfmt() -> bool:
    binfmt = pathlib.Path("/proc/sys/fs/binfmt_misc/appimage_type_2")
    try:
        return binfmt.is_file() and binfmt.read_text(encoding="utf-8", errors="replace").startswith("enabled")
    except OSError:
        return False


def _appimage_squashfs_offset(path: pathlib.Path) -> int:
    with path.open("rb") as fh:
        ehdr = fh.read(64)
    if len(ehdr) < 64 or ehdr[:4] != b"\x7fELF":
        raise RuntimeError(f"{path}: not an ELF AppImage")
    ei_class = ehdr[4]
    ei_data = ehdr[5]
    endian = "<" if ei_data == 1 else ">"
    if ei_class == 2:  # 64-bit ELF
        e_shoff = struct.unpack_from(f"{endian}Q", ehdr, 40)[0]
        e_shentsize, e_shnum = struct.unpack_from(f"{endian}HH", ehdr, 58)
    elif ei_class == 1:  # 32-bit ELF
        e_shoff = struct.unpack_from(f"{endian}I", ehdr, 32)[0]
        e_shentsize, e_shnum = struct.unpack_from(f"{endian}HH", ehdr, 46)
    else:
        raise RuntimeError(f"{path}: unknown ELF class {ei_class}")
    return int(e_shoff + e_shentsize * e_shnum)


def _read_appimage_via_unsquashfs(path: pathlib.Path, unsquashfs: str) -> dict[str, int]:
    offset = _appimage_squashfs_offset(path)
    res = subprocess.run(
        [unsquashfs, "-o", str(offset), "-ll", str(path)],
        capture_output=True,
        text=True,
        check=False,
        timeout=120,
    )
    if res.returncode != 0:
        raise RuntimeError(f"unsquashfs failed ({res.returncode}) for {path}: {res.stderr.strip()}")
    entries: dict[str, int] = {}
    for line in res.stdout.splitlines():
        match = _UNSQUASHFS_LINE_RE.match(line.strip())
        if not match:
            continue
        mode = match.group("mode")
        if not mode.startswith("-"):
            continue
        raw_path = match.group("path")
        if raw_path.startswith("squashfs-root/"):
            raw_path = raw_path[len("squashfs-root/") :]
        rel = normalize_entry_path(raw_path)
        if rel:
            entries[rel] = int(match.group("size"))
    return entries


def read_appimage(path: pathlib.Path) -> dict[str, int]:
    # On NixOS with `programs.appimage.binfmt = true`, executing a Type 2 AppImage runs
    # `appimage-run` (which launches the GUI app instead of passing `--appimage-extract`).
    if _is_type2_appimage(path) and _has_appimage_binfmt():
        unsquashfs = shutil.which("unsquashfs")
        if unsquashfs:
            return _read_appimage_via_unsquashfs(path, unsquashfs)

    appimage_abs = path.resolve()
    env = os.environ.copy()
    env["APPIMAGE_EXTRACT_AND_RUN"] = "1"
    with tempfile.TemporaryDirectory(prefix="brulion-appimage-") as tmp_str:
        res = subprocess.run(
            [str(appimage_abs), "--appimage-extract"],
            cwd=tmp_str,
            env=env,
            capture_output=True,
            text=True,
            check=False,
            timeout=180,
        )
        if res.returncode != 0:
            detail = (res.stderr or res.stdout).strip()
            raise RuntimeError(f"{path}: --appimage-extract failed ({res.returncode}): {detail}")
        squashfs_root = pathlib.Path(tmp_str) / "squashfs-root"
        if not squashfs_root.is_dir():
            raise RuntimeError(f"{path}: --appimage-extract did not create squashfs-root/")
        return collect_tree_entries(squashfs_root)


def _read_dmg_via_7z(path: pathlib.Path, seven_zip: str) -> dict[str, int]:
    res = subprocess.run(
        [seven_zip, "l", "-slt", str(path)],
        capture_output=True,
        text=True,
        check=False,
        timeout=120,
    )
    if res.returncode != 0:
        raise RuntimeError(f"7z failed ({res.returncode}) listing {path}: {res.stderr.strip()}")
    raw_entries: dict[str, int] = {}
    in_items = False
    current: dict[str, str] = {}

    def flush() -> None:
        if not current:
            return
        raw_path = current.get("Path", "")
        is_folder = current.get("Folder") == "+" or "D" in current.get("Attributes", "")
        size_s = current.get("Size", "").strip()
        if raw_path and not is_folder and size_s.isdigit():
            rel = normalize_entry_path(raw_path)
            if rel:
                raw_entries[rel] = int(size_s)
        current.clear()

    for line in res.stdout.splitlines():
        stripped = line.strip()
        if not in_items:
            if stripped == "----------":
                in_items = True
            continue
        if not stripped:
            flush()
            continue
        if " = " in line:
            key, val = line.split(" = ", 1)
            current[key.strip()] = val.strip()
    flush()

    # Strip the single DMG volume root directory (e.g. `Brulion/Brulion.app/...` -> `Brulion.app/...`).
    top_levels = {p.split("/", 1)[0] for p in raw_entries if "/" in p}
    if len(top_levels) == 1:
        prefix = next(iter(top_levels)) + "/"
        return {
            (p[len(prefix) :] if p.startswith(prefix) else p): size
            for p, size in raw_entries.items()
        }
    return raw_entries


def read_dmg(path: pathlib.Path) -> dict[str, int]:
    hdiutil = shutil.which("hdiutil")
    if not hdiutil:
        if sys.platform != "darwin":
            seven_zip = _find_7z()
            if seven_zip:
                return _read_dmg_via_7z(path, seven_zip)
        raise RuntimeError(f"{path}: `hdiutil` is required to mount and verify macOS .dmg packages")

    tmpdir = pathlib.Path(tempfile.mkdtemp(prefix="brulion-dmg-"))
    mount_dir = (tmpdir / "mnt").resolve()
    mount_dir.mkdir(parents=True, exist_ok=True)
    attached = False
    actual_mount = mount_dir
    dev_entry: str | None = None
    try:
        proc = subprocess.run(
            [
                hdiutil,
                "attach",
                "-nobrowse",
                "-readonly",
                "-plist",
                "-mountpoint",
                str(mount_dir),
                str(path.resolve()),
            ],
            capture_output=True,
            check=False,
            timeout=120,
        )
        if proc.returncode != 0:
            err = (proc.stderr or proc.stdout).decode("utf-8", errors="replace").strip()
            raise RuntimeError(f"hdiutil attach failed ({proc.returncode}) for {path}: {err}")
        attached = True
        try:
            plist = plistlib.loads(proc.stdout)
        except Exception:
            plist = {}
        entities = plist.get("system-entities", []) if isinstance(plist, dict) else []
        for entity in entities:
            if not isinstance(entity, dict):
                continue
            if dev_entry is None and isinstance(entity.get("dev-entry"), str):
                dev_entry = entity["dev-entry"]
            if isinstance(entity.get("mount-point"), str):
                actual_mount = pathlib.Path(entity["mount-point"])
        return collect_tree_entries(actual_mount)
    finally:
        if attached:
            detached = False
            for target in (str(actual_mount), dev_entry):
                if not target:
                    continue
                for flags in (["-quiet"], ["-force", "-quiet"]):
                    res = subprocess.run(
                        [hdiutil, "detach", *flags, target],
                        capture_output=True,
                        check=False,
                        timeout=60,
                    )
                    if res.returncode == 0:
                        detached = True
                        break
                if detached:
                    break
        shutil.rmtree(tmpdir, ignore_errors=True)


def read_nsis_exe(path: pathlib.Path) -> dict[str, int]:
    seven_zip = _find_7z()
    if not seven_zip:
        raise RuntimeError(f"{path}: 7-Zip (`7z`) is required to unpack Windows NSIS installers")
    tmpdir = pathlib.Path(tempfile.mkdtemp(prefix="brulion-nsis-"))
    try:
        res = subprocess.run(
            [seven_zip, "x", "-y", f"-o{tmpdir}", str(path.resolve())],
            capture_output=True,
            text=True,
            check=False,
            timeout=180,
        )
        if res.returncode != 0:
            detail = (res.stderr or res.stdout).strip()
            raise RuntimeError(f"7z extraction failed ({res.returncode}) for {path}: {detail}")
        return collect_tree_entries(tmpdir)
    finally:
        shutil.rmtree(tmpdir, ignore_errors=True)


def _read_msi_log_tail(log_path: pathlib.Path) -> str:
    if not log_path.is_file():
        return ""
    raw = log_path.read_bytes()
    for enc in ("utf-16-le", "utf-8"):
        try:
            text = raw.decode(enc)
            lines = [ln.strip() for ln in text.splitlines() if ln.strip()]
            return "\n".join(lines[-20:])
        except UnicodeDecodeError:
            continue
    return raw.decode("utf-8", errors="replace")[-1000:]


def read_msi(path: pathlib.Path) -> dict[str, int]:
    tmpdir = pathlib.Path(tempfile.mkdtemp(prefix="brulion-msi-"))
    out_dir = tmpdir / "out"
    out_dir.mkdir(parents=True, exist_ok=True)
    try:
        if sys.platform == "win32":
            msiexec = shutil.which("msiexec") or shutil.which("msiexec.exe")
            if not msiexec:
                raise RuntimeError(f"{path}: `msiexec.exe` not found on Windows")
            log_path = tmpdir / "msiexec.log"
            msi_abs = os.path.abspath(str(path))
            out_abs = os.path.abspath(str(out_dir))
            log_abs = os.path.abspath(str(log_path))
            for val in (msiexec, msi_abs, out_abs, log_abs):
                if '"' in val:
                    raise RuntimeError(f"unexpected quote in path: {val}")
            # Pass a verbatim Windows command line so `TARGETDIR="..."` keeps quotes around the
            # value rather than around the entire `TARGETDIR=...` token.
            cmd = f'"{msiexec}" /a "{msi_abs}" /qn /l*v "{log_abs}" TARGETDIR="{out_abs}"'
            res = subprocess.run(cmd, capture_output=True, text=True, check=False, timeout=180)
            if res.returncode != 0:
                tail = _read_msi_log_tail(log_path)
                detail = (res.stderr or res.stdout or tail).strip()
                raise RuntimeError(f"msiexec /a failed ({res.returncode}) for {path}: {detail}")
        else:
            msiextract = shutil.which("msiextract")
            if not msiextract:
                raise RuntimeError(
                    f"{path}: `msiextract` (msitools) is required to unpack .msi packages outside Windows"
                )
            res = subprocess.run(
                [msiextract, "-C", str(out_dir), str(path.resolve())],
                capture_output=True,
                text=True,
                check=False,
                timeout=180,
            )
            if res.returncode != 0:
                detail = (res.stderr or res.stdout).strip()
                raise RuntimeError(f"msiextract failed ({res.returncode}) for {path}: {detail}")
        # `msiexec /a` also writes a copy of the `.msi` into TARGETDIR; skip `.msi` files.
        return collect_tree_entries(out_dir, skip_suffixes=(".msi",))
    finally:
        shutil.rmtree(tmpdir, ignore_errors=True)


def read_zip(path: pathlib.Path) -> dict[str, int]:
    entries: dict[str, int] = {}
    with zipfile.ZipFile(path, "r") as zf:
        for info in zf.infolist():
            if info.is_dir():
                continue
            rel = normalize_entry_path(info.filename)
            if rel:
                entries[rel] = info.file_size
    return entries


def check_package(path: pathlib.Path, *, source_sizes: dict[str, int] | None = None) -> list[str]:
    """Inspect one desktop package file and return a list of problems (empty = OK)."""
    if not path.is_file():
        return [f"{path}: package file does not exist"]
    suffix = path.suffix.lower()
    label = path.name
    try:
        if suffix == ".deb":
            entries = read_deb(path)
            return verify_entries(
                label,
                entries,
                expected_exe="usr/bin/brulion",
                expected_dict_dir="usr/lib/Brulion/dictionaries",
                source_sizes=source_sizes,
            )
        if suffix == ".rpm":
            entries = read_rpm(path)
            return verify_entries(
                label,
                entries,
                expected_exe="usr/bin/brulion",
                expected_dict_dir="usr/lib/Brulion/dictionaries",
                source_sizes=source_sizes,
            )
        if suffix == ".appimage":
            entries = read_appimage(path)
            return verify_entries(
                label,
                entries,
                expected_exe="usr/bin/brulion",
                expected_dict_dir="usr/lib/Brulion/dictionaries",
                source_sizes=source_sizes,
            )
        if suffix == ".dmg":
            entries = read_dmg(path)
            return verify_entries(
                label,
                entries,
                expected_exe="Brulion.app/Contents/MacOS/brulion",
                expected_dict_dir="Brulion.app/Contents/Resources/dictionaries",
                source_sizes=source_sizes,
            )
        if suffix == ".exe":
            entries = read_nsis_exe(path)
            return verify_entries(
                label,
                entries,
                expected_exe="brulion.exe",
                expected_dict_dir="dictionaries",
                source_sizes=source_sizes,
            )
        if suffix == ".msi":
            entries = read_msi(path)
            return verify_entries(
                label,
                entries,
                expected_exe=None,
                expected_dict_dir=None,
                exe_basename="brulion.exe",
                source_sizes=source_sizes,
            )
        if suffix == ".zip":
            entries = read_zip(path)
            return verify_entries(
                label,
                entries,
                expected_exe="brulion.exe",
                expected_dict_dir="dictionaries",
                source_sizes=source_sizes,
            )
    except RuntimeError as exc:
        return [str(exc)]
    return [f"{path}: unsupported desktop package format `{suffix}`"]


def check_directory(
    directory: pathlib.Path,
    platform: str,
    *,
    source_sizes: dict[str, int] | None = None,
) -> tuple[list[pathlib.Path], list[str]]:
    """Verify every expected desktop package in `directory` for `platform` (`linux`/`macos`/`windows`)."""
    if not directory.is_dir():
        return [], [f"{directory}: staged package directory does not exist"]
    required_suffixes = PLATFORM_REQUIRED_SUFFIXES[platform]
    files = sorted(p for p in directory.iterdir() if p.is_file())
    problems: list[str] = []
    checked: list[pathlib.Path] = []
    for suffix in required_suffixes:
        matches = [p for p in files if p.suffix.lower() == suffix]
        if not matches:
            problems.append(
                f"{directory}: no `{suffix}` package found for platform `{platform}`"
            )
            continue
        for pkg in matches:
            checked.append(pkg)
            problems.extend(check_package(pkg, source_sizes=source_sizes))
    return checked, problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Verify bundled Hunspell dictionaries inside built Tauri desktop packages."
    )
    parser.add_argument(
        "--dir",
        type=pathlib.Path,
        help="Directory holding staged desktop packages (e.g. dist-desktop).",
    )
    parser.add_argument(
        "--platform",
        choices=sorted(PLATFORM_REQUIRED_SUFFIXES),
        help="Target platform when using --dir (linux, macos, windows).",
    )
    parser.add_argument(
        "--source-dir",
        type=pathlib.Path,
        help="Optional source dictionary directory (e.g. src-tauri/resources/dictionaries) to verify exact byte sizes.",
    )
    parser.add_argument(
        "packages",
        nargs="*",
        type=pathlib.Path,
        help="Explicit package file path(s) to verify.",
    )
    args = parser.parse_args(argv)

    if args.dir is None and not args.packages:
        parser.error("provide either --dir <dir> --platform <platform> or one or more package paths")
    if args.dir is not None and args.platform is None:
        parser.error("--platform is required when --dir is specified")

    try:
        source_sizes = load_source_sizes(args.source_dir) if args.source_dir is not None else None
    except RuntimeError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    checked: list[pathlib.Path] = []
    problems: list[str] = []

    if args.dir is not None:
        dir_checked, dir_problems = check_directory(args.dir, args.platform, source_sizes=source_sizes)
        checked.extend(dir_checked)
        problems.extend(dir_problems)

    for pkg in args.packages:
        checked.append(pkg)
        problems.extend(check_package(pkg, source_sizes=source_sizes))

    if problems:
        for problem in problems:
            print(f"FAIL: {problem}", file=sys.stderr)
        return 1

    for pkg in checked:
        print(f"OK: {pkg.name} ({len(REQUIRED_DICTIONARY_FILES)} dictionary files + {len(REQUIRED_NOTICE_FILES)} notices)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
