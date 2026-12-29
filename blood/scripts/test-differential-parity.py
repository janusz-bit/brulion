#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Automated Rust <-> Blood differential parity test suite.

Loads both compiled C11 shared libraries directly in-process via ctypes:
  - Rust:  `libbrulion_platform_ffi.so` (`brulion-app-shell`, contracts/brulion_ffi.h)
  - Blood: `libbrulion_blood.so` (`brulion_shell`, blood/cabi/brulion_blood_ffi.h)

Runs identical vault fixtures (Polish diacritics `ąćęłńóśźż`, encrypted siblings
`.mdenc`/`.encrypted`/`.md.encrypted`/NFD, corrupted `.brulion/bookmarks.json`,
bases CAS/onlyNew, habits, gym, and core mutating/domain RPCs) through both
engines and fails non-zero on any behavioral, data-safety, or disk-state drift.

Usage:
  python3 blood/scripts/test-differential-parity.py \
      --rust-lib /path/to/libbrulion_platform_ffi.so \
      --blood-lib /path/to/libbrulion_blood.so
"""

from __future__ import annotations

import argparse
import ctypes
import datetime
import json
import os
import pathlib
import sys
import tempfile
from typing import Any


BRULION_STATUS_OK = 0
BRULION_STATUS_RPC_ERROR = 3
BLOOD_STATUS_BUFFER_TOO_SMALL = 6
PLATFORM_LINUX = 0

CIPHER = '{"version":"3.0","hint":"tajne haslo","encodedData":"QUJD"}'


class BrulionBytes(ctypes.Structure):
    _fields_ = [
        ("ptr", ctypes.c_void_p),
        ("len", ctypes.c_size_t),
        ("cap", ctypes.c_size_t),
    ]


class RpcOutcome:
    def __init__(self, ok: bool, payload: Any, raw: str, status: int) -> None:
        self.ok = ok
        self.payload = payload
        self.raw = raw
        self.status = status

    @property
    def error_code(self) -> str:
        if self.ok or not isinstance(self.payload, dict):
            return ""
        return str(self.payload.get("code", ""))

    def __repr__(self) -> str:
        return f"RpcOutcome(ok={self.ok}, status={self.status}, payload={self.payload!r})"


class RustSession:
    def __init__(self, lib: ctypes.CDLL, config_dir: pathlib.Path, data_dir: pathlib.Path) -> None:
        self.lib = lib
        self.handle = ctypes.c_void_p()
        cfg = str(config_dir).encode("utf-8")
        dat = str(data_dir).encode("utf-8")
        st = lib.brulion_session_new(
            cfg, len(cfg), dat, len(dat), PLATFORM_LINUX, ctypes.byref(self.handle)
        )
        if st != BRULION_STATUS_OK or not self.handle.value:
            raise RuntimeError(f"Rust brulion_session_new failed with status={st}")

    def call(self, method: str, params: dict[str, Any] | None = None) -> RpcOutcome:
        mb = method.encode("utf-8")
        pb = json.dumps(params if params is not None else {}, ensure_ascii=False).encode("utf-8")
        out = BrulionBytes()
        st = self.lib.brulion_session_rpc_call(
            self.handle, mb, len(mb), pb, len(pb), ctypes.byref(out)
        )
        try:
            if out.ptr and out.len:
                raw = ctypes.string_at(out.ptr, out.len).decode("utf-8")
            else:
                raw = ""
        finally:
            self.lib.brulion_bytes_free(out)
        payload = json.loads(raw) if raw else None
        if st == BRULION_STATUS_OK:
            return RpcOutcome(True, payload, raw, st)
        if st == BRULION_STATUS_RPC_ERROR:
            return RpcOutcome(False, payload, raw, st)
        raise RuntimeError(f"Rust RPC '{method}' unexpected C status={st}: {raw}")

    def close(self) -> None:
        if self.handle.value:
            self.lib.brulion_session_free(self.handle)
            self.handle = ctypes.c_void_p()


class BloodSession:
    def __init__(self, lib: ctypes.CDLL, config_dir: pathlib.Path, data_dir: pathlib.Path) -> None:
        self.lib = lib
        self.handle = ctypes.c_uint64(0)
        cfg = str(config_dir).encode("utf-8")
        dat = str(data_dir).encode("utf-8")
        st = lib.brulion_blood_session_new_disk(
            cfg, len(cfg), dat, len(dat), PLATFORM_LINUX, ctypes.byref(self.handle)
        )
        self._assert_no_trap("session_new_disk")
        if st != BRULION_STATUS_OK or not self.handle.value:
            raise RuntimeError(f"Blood brulion_blood_session_new_disk failed with status={st}")

    def _assert_no_trap(self, ctx: str) -> None:
        code = int(self.lib.blood_last_trap_code())
        if code != 0:
            msg_ptr = self.lib.blood_last_trap_msg()
            msg = ctypes.cast(msg_ptr, ctypes.c_char_p).value.decode("utf-8", "replace") if msg_ptr else ""
            raise RuntimeError(f"Blood trapped during {ctx}: code={code} msg={msg!r}")

    def call(self, method: str, params: dict[str, Any] | None = None) -> RpcOutcome:
        mb = method.encode("utf-8")
        pb = json.dumps(params if params is not None else {}, ensure_ascii=False).encode("utf-8")
        cap = 4096
        needed = ctypes.c_uint64(0)
        while True:
            buf = ctypes.create_string_buffer(cap)
            st = self.lib.brulion_blood_session_rpc_call(
                self.handle,
                mb,
                len(mb),
                pb,
                len(pb),
                ctypes.cast(buf, ctypes.POINTER(ctypes.c_uint8)),
                cap,
                ctypes.byref(needed),
            )
            self._assert_no_trap(method)
            if st == BLOOD_STATUS_BUFFER_TOO_SMALL:
                cap = max(int(needed.value) + 16, cap * 2)
                if cap > 64 * 1024 * 1024:
                    raise RuntimeError(f"Blood RPC '{method}' exceeded 64 MiB cap")
                continue
            raw = ctypes.string_at(buf, int(needed.value)).decode("utf-8") if needed.value else ""
            payload = json.loads(raw) if raw else None
            if st == BRULION_STATUS_OK:
                return RpcOutcome(True, payload, raw, st)
            if st == BRULION_STATUS_RPC_ERROR:
                return RpcOutcome(False, payload, raw, st)
            raise RuntimeError(f"Blood RPC '{method}' unexpected C status={st}: {raw}")

    def close(self) -> None:
        if self.handle.value:
            self.lib.brulion_blood_session_free(self.handle)
            self.handle = ctypes.c_uint64(0)


def load_rust_lib(path: str) -> ctypes.CDLL:
    lib = ctypes.CDLL(path)
    lib.brulion_ffi_abi_version.restype = ctypes.c_uint32
    lib.brulion_bytes_free.argtypes = [BrulionBytes]
    lib.brulion_bytes_free.restype = None
    lib.brulion_session_new.argtypes = [
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.c_uint32,
        ctypes.POINTER(ctypes.c_void_p),
    ]
    lib.brulion_session_new.restype = ctypes.c_uint32
    lib.brulion_session_free.argtypes = [ctypes.c_void_p]
    lib.brulion_session_free.restype = None
    lib.brulion_session_rpc_call.argtypes = [
        ctypes.c_void_p,
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.POINTER(BrulionBytes),
    ]
    lib.brulion_session_rpc_call.restype = ctypes.c_uint32
    assert lib.brulion_ffi_abi_version() == 1, "Unexpected Rust FFI ABI version"
    return lib


def load_blood_lib(path: str) -> ctypes.CDLL:
    lib = ctypes.CDLL(path)
    lib.brulion_blood_abi_version.restype = ctypes.c_uint32
    lib.blood_thread_enter.restype = ctypes.c_int32
    lib.blood_thread_leave.restype = None
    lib.blood_last_trap_code.restype = ctypes.c_int32
    lib.blood_last_trap_msg.restype = ctypes.c_void_p
    lib.brulion_blood_session_new_disk.argtypes = [
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.c_uint32,
        ctypes.POINTER(ctypes.c_uint64),
    ]
    lib.brulion_blood_session_new_disk.restype = ctypes.c_uint32
    lib.brulion_blood_session_free.argtypes = [ctypes.c_uint64]
    lib.brulion_blood_session_free.restype = ctypes.c_uint32
    lib.brulion_blood_session_rpc_call.argtypes = [
        ctypes.c_uint64,
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.POINTER(ctypes.c_uint8),
        ctypes.c_size_t,
        ctypes.POINTER(ctypes.c_uint64),
    ]
    lib.brulion_blood_session_rpc_call.restype = ctypes.c_uint32
    assert lib.brulion_blood_abi_version() == 1, "Unexpected Blood C ABI version"
    lib.blood_thread_enter()
    return lib


def seed_vault(vault: pathlib.Path, files: dict[str, str]) -> None:
    vault.mkdir(parents=True, exist_ok=True)
    for rel, content in files.items():
        p = vault / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(content, encoding="utf-8")


def assert_eq(label: str, rust_val: Any, blood_val: Any) -> None:
    if rust_val != blood_val:
        raise AssertionError(f"PARITY DRIFT [{label}]:\n  rust ={rust_val!r}\n  blood={blood_val!r}")


def open_pair(
    rust_lib: ctypes.CDLL,
    blood_lib: ctypes.CDLL,
    tmp: pathlib.Path,
    name: str,
    files: dict[str, str],
) -> tuple[pathlib.Path, pathlib.Path, RustSession, BloodSession]:
    r_root = tmp / f"{name}_rust"
    b_root = tmp / f"{name}_blood"
    r_vault = r_root / "vault"
    b_vault = b_root / "vault"
    seed_vault(r_vault, files)
    seed_vault(b_vault, files)
    rs = RustSession(rust_lib, r_root / "cfg", r_root / "data")
    bs = BloodSession(blood_lib, b_root / "cfg", b_root / "data")
    r_open = rs.call("vault.open", {"path": str(r_vault)})
    b_open = bs.call("vault.open", {"path": str(b_vault)})
    assert r_open.ok, f"Rust vault.open failed for {name}: {r_open}"
    assert b_open.ok, f"Blood vault.open failed for {name}: {b_open}"
    return r_vault, b_vault, rs, bs


def test_encrypted_siblings(rust_lib: ctypes.CDLL, blood_lib: ctypes.CDLL, tmp: pathlib.Path) -> None:
    today = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d")
    fixtures = {
        ".brulion/config.json": json.dumps({"journalsFolder": "journals"}),
        "Dom.mdenc": CIPHER,
        "Leg.encrypted": CIPHER,
        "Double.md.encrypted": CIPHER,
        "Z\u0307o\u0301\u0142w.mdenc": CIPHER,
        "A\u0328c\u0301e\u0328\u0142n\u0301o\u0301s\u0301z\u0301z\u0307.mdenc": CIPHER,
        "Projekty/Tajny.MDENC": CIPHER,
        f"journals/{today}.mdenc": CIPHER,
        "Zwykla.md": "# Zwykla\nlinia 1\nlinia 2\n",
        "Tajny.md": "# Tajny\n",
    }
    rv, bv, rs, bs = open_pair(rust_lib, blood_lib, tmp, "enc_siblings", fixtures)
    try:
        assert rs.call("settings.set", {"patch": {"language": "pl"}}).ok
        assert bs.call("settings.set", {"patch": {"language": "pl"}}).ok
        # 1. Plaintext sibling creation attempts must NEVER create a plain .md file or leak ciphertext,
        #    and both Rust and Blood must return the exact same non-leaking encrypted metadata read-through.
        create_cases = [
            ("Dom", "Dom.md", "Dom.mdenc"),
            ("dom", "dom.md", "Dom.mdenc"),
            ("Leg", "Leg.md", "Leg.encrypted"),
            ("Double", "Double.md", "Double.md.encrypted"),
            ("Żółw", "Żółw.md", "Z\u0307o\u0301\u0142w.mdenc"),
            ("ąćęłńóśźż", "ąćęłńóśźż.md", "A\u0328c\u0301e\u0328\u0142n\u0301o\u0301s\u0301z\u0301z\u0307.mdenc"),
        ]
        for title, forbidden_plain, enc_rel in create_cases:
            ro = rs.call("page.create", {"title": title, "content": "plain"})
            bo = bs.call("page.create", {"title": title, "content": "plain"})
            assert not (rv / forbidden_plain).exists(), f"Rust created forbidden {forbidden_plain}"
            assert not (bv / forbidden_plain).exists(), f"Blood created forbidden {forbidden_plain}"
            assert (rv / enc_rel).read_text("utf-8") == CIPHER
            assert (bv / enc_rel).read_text("utf-8") == CIPHER
            assert ro.ok and bo.ok, f"page.create encrypted read-through failed for {title}: rust={ro} blood={bo}"
            assert bo.payload.get("existing") is True, f"Blood missing existing=true for {title}: {bo}"
            assert bo.payload.get("encrypted") is True, f"Blood missing encrypted=true for {title}: {bo}"
            assert bo.payload.get("unlocked") is False, f"Blood missing unlocked=false for {title}: {bo}"
            assert bo.payload.get("content") == "", f"Blood leaked content for {title}: {bo}"
            assert "QUJD" not in bo.raw and "encodedData" not in bo.raw and "plain" not in bo.raw
            assert_eq(f"page.create encrypted key set ({title})", set(ro.payload.keys()), set(bo.payload.keys()))
            r_cmp = {k: v for k, v in ro.payload.items() if k not in ("vaultPath", "updatedAt")}
            b_cmp = {k: v for k, v in bo.payload.items() if k not in ("vaultPath", "updatedAt")}
            assert_eq(f"page.create encrypted payload ({title})", r_cmp, b_cmp)
            assert_eq(f"page.create rust vaultPath ({title})", ro.payload.get("vaultPath"), str(rv))
            assert_eq(f"page.create blood vaultPath ({title})", bo.payload.get("vaultPath"), str(bv))

        # Nested folder case-insensitive encrypted sibling via canonical folderId
        ro_nest = rs.call("page.create", {"title": "tajny", "folderId": "projekty", "content": "plain"})
        bo_nest = bs.call("page.create", {"title": "tajny", "folderId": "projekty", "content": "plain"})
        assert not (rv / "projekty/tajny.md").exists()
        assert not (bv / "projekty/tajny.md").exists()
        assert ro_nest.ok and bo_nest.ok, f"nested page.create encrypted read-through failed: rust={ro_nest} blood={bo_nest}"
        assert_eq("page.create nested key set", set(ro_nest.payload.keys()), set(bo_nest.payload.keys()))
        r_ncmp = {k: v for k, v in ro_nest.payload.items() if k not in ("vaultPath", "updatedAt")}
        b_ncmp = {k: v for k, v in bo_nest.payload.items() if k not in ("vaultPath", "updatedAt")}
        assert_eq("page.create nested encrypted payload", r_ncmp, b_ncmp)
        assert_eq("page.create nested rust vaultPath", ro_nest.payload.get("vaultPath"), str(rv))
        assert_eq("page.create nested blood vaultPath", bo_nest.payload.get("vaultPath"), str(bv))

        # 2. Rename & move onto encrypted sibling stems MUST fail on both backends.
        ro_ren = rs.call("page.rename", {"pageId": "Zwykla.md", "newTitle": "dom"})
        bo_ren = bs.call("page.rename", {"pageId": "Zwykla.md", "newTitle": "dom"})
        assert not ro_ren.ok, f"Rust allowed rename onto Dom.mdenc: {ro_ren}"
        assert not bo_ren.ok and bo_ren.error_code == "already_exists", f"Blood allowed rename: {bo_ren}"
        assert not (rv / "dom.md").exists() and not (bv / "dom.md").exists()
        assert (rv / "Zwykla.md").exists() and (bv / "Zwykla.md").exists()

        ro_mov = rs.call("page.move", {"pageId": "Tajny.md", "targetFolder": "Projekty"})
        bo_mov = bs.call("page.move", {"pageId": "Tajny.md", "targetFolder": "Projekty"})
        assert not ro_mov.ok, f"Rust allowed move onto Projekty/Tajny.MDENC: {ro_mov}"
        assert not bo_mov.ok and bo_mov.error_code == "already_exists", f"Blood allowed move: {bo_mov}"
        assert not (rv / "Projekty/Tajny.md").exists() and not (bv / "Projekty/Tajny.md").exists()
        assert (rv / "Tajny.md").exists() and (bv / "Tajny.md").exists()

        # 3. Encrypted journal day must never receive a plain sibling and must return exact read-through parity.
        for create_flag in (True, False):
            r_jd = rs.call("journal.dayPage", {"date": today, "create": create_flag})
            b_jd = bs.call("journal.dayPage", {"date": today, "create": create_flag})
            assert not (rv / f"journals/{today}.md").exists()
            assert not (bv / f"journals/{today}.md").exists()
            assert r_jd.ok and b_jd.ok, f"journal.dayPage (create={create_flag}) failed: rust={r_jd} blood={b_jd}"
            assert_eq(f"journal.dayPage encrypted payload (create={create_flag})", r_jd.payload, b_jd.payload)
            assert_eq("journal.dayPage pageId", b_jd.payload.get("pageId"), f"journals/{today}.mdenc")
            assert_eq("journal.dayPage exists", b_jd.payload.get("exists"), True)

        b_jc = bs.call("journal.capture", {"text": "Kupić chleb"})
        assert not b_jc.ok and b_jc.error_code == "already_exists", f"Blood allowed journal.capture: {b_jc}"
        assert not (bv / f"journals/{today}.md").exists()

        # 4. page.followLink opens existing encrypted note without creating plain sibling.
        r_fl = rs.call("page.followLink", {"target": "Żółw", "from": "Zwykla.md"})
        b_fl = bs.call("page.followLink", {"target": "Żółw", "create": True})
        assert r_fl.ok and r_fl.payload.get("created") is False, f"Rust followLink: {r_fl}"
        assert b_fl.ok and b_fl.payload.get("created") is False, f"Blood followLink: {b_fl}"
        assert not (rv / "Żółw.md").exists() and not (bv / "Żółw.md").exists()

        # Verify all ciphertexts untouched on both sides.
        for enc_rel in [
            "Dom.mdenc",
            "Leg.encrypted",
            "Double.md.encrypted",
            "Z\u0307o\u0301\u0142w.mdenc",
            "A\u0328c\u0301e\u0328\u0142n\u0301o\u0301s\u0301z\u0301z\u0307.mdenc",
            "Projekty/Tajny.MDENC",
            f"journals/{today}.mdenc",
        ]:
            assert (rv / enc_rel).read_text("utf-8") == CIPHER
            assert (bv / enc_rel).read_text("utf-8") == CIPHER
        print("PASS [1/4]: encrypted sibling invariants and read-through parity exact (Rust & Blood)")
    finally:
        rs.close()
        bs.close()


def test_bases_cas_parity(rust_lib: ctypes.CDLL, blood_lib: ctypes.CDLL, tmp: pathlib.Path) -> None:
    fixtures = {"Notatka.md": "---\nstatus: active\n---\n# Notatka\nZażółć gęślą jaźń.\n"}
    rv, bv, rs, bs = open_pair(rust_lib, blood_lib, tmp, "bases_cas", fixtures)
    try:
        yaml_v1 = "views:\n  - type: table\n    name: Pierwsza\n"
        yaml_v2 = "views:\n  - type: table\n    name: Druga\n"
        yaml_ext = "views:\n  - type: table\n    name: Zewnętrzna\n"

        # 1. onlyNew create -> EXACT same FNV-1a 64 hash!
        ro = rs.call("bases.save", {"path": "Zażółć.base", "yaml": yaml_v1, "onlyNew": True})
        bo = bs.call("bases.save", {"path": "Zażółć.base", "yaml": yaml_v1, "onlyNew": True})
        assert ro.ok and bo.ok, f"bases.save create failed: rust={ro} blood={bo}"
        assert_eq("bases.save initial hash", ro.payload["hash"], bo.payload["hash"])
        h1 = ro.payload["hash"]

        # 2. Duplicate create (exact, case-folded, NFD Polish) -> BOTH fail with "exists"!
        for dup_path in ["Zażółć.base", "zażółć.base", "Zaz\u0307o\u0301\u0142c\u0301.base"]:
            rd = rs.call("bases.save", {"path": dup_path, "yaml": yaml_v2, "onlyNew": True})
            bd = bs.call("bases.save", {"path": dup_path, "yaml": yaml_v2, "onlyNew": True})
            assert_eq(f"bases.save onlyNew ok ({dup_path})", rd.ok, bd.ok)
            assert_eq(f"bases.save onlyNew code ({dup_path})", rd.error_code, bd.error_code)
            assert rd.error_code == "exists"
            assert (rv / "Zażółć.base").read_text("utf-8") == yaml_v1
            assert (bv / "Zażółć.base").read_text("utf-8") == yaml_v1

        # 3. External edit -> stale expectedHash -> BOTH fail with "conflict"!
        (rv / "Zażółć.base").write_text(yaml_ext, encoding="utf-8")
        (bv / "Zażółć.base").write_text(yaml_ext, encoding="utf-8")
        rc = rs.call("bases.save", {"path": "Zażółć.base", "yaml": yaml_v2, "expectedHash": h1})
        bc = bs.call("bases.save", {"path": "Zażółć.base", "yaml": yaml_v2, "expectedHash": h1})
        assert_eq("bases.save conflict ok", rc.ok, bc.ok)
        assert_eq("bases.save conflict code", rc.error_code, bc.error_code)
        assert rc.error_code == "conflict"
        assert (rv / "Zażółć.base").read_text("utf-8") == yaml_ext
        assert (bv / "Zażółć.base").read_text("utf-8") == yaml_ext

        # 4. Restore v1 -> matching expectedHash -> BOTH succeed with identical new hash!
        (rv / "Zażółć.base").write_text(yaml_v1, encoding="utf-8")
        (bv / "Zażółć.base").write_text(yaml_v1, encoding="utf-8")
        ru = rs.call("bases.save", {"path": "Zażółć.base", "yaml": yaml_v2, "expectedHash": h1})
        bu = bs.call("bases.save", {"path": "Zażółć.base", "yaml": yaml_v2, "expectedHash": h1})
        assert ru.ok and bu.ok, f"bases.save CAS update failed: rust={ru} blood={bu}"
        assert_eq("bases.save updated hash", ru.payload["hash"], bu.payload["hash"])
        h2 = ru.payload["hash"]
        assert h2 != h1

        # 5. External delete -> expectedHash -> BOTH fail with "not_found"!
        (rv / "Zażółć.base").unlink()
        (bv / "Zażółć.base").unlink()
        rg = rs.call("bases.save", {"path": "Zażółć.base", "yaml": yaml_v1, "expectedHash": h2})
        bg = bs.call("bases.save", {"path": "Zażółć.base", "yaml": yaml_v1, "expectedHash": h2})
        assert_eq("bases.save deleted ok", rg.ok, bg.ok)
        assert_eq("bases.save deleted code", rg.error_code, bg.error_code)
        assert rg.error_code == "not_found"
        assert not (rv / "Zażółć.base").exists() and not (bv / "Zażółć.base").exists()

        # 6. bases.saveCells CAS compares expectedValue against unquoted YAML display value
        #    (double-quoted, single-quoted, escaped quotes, apostrophe, plain, empty, bool,
        #    number, and Polish diacritics).
        fm_page = "Zadanie.md"
        fm_note = (
            "---\n"
            'dq: "todo"\n'
            "sq: 'żółć'\n"
            'esc: "a \\"b\\""\n'
            "apos: 'it''s ok'\n"
            "plain: ąćęłńóśźż\n"
            'empty_dq: ""\n'
            "empty_sq: ''\n"
            "empty_null: null\n"
            "empty_tilde: ~\n"
            "flag: true\n"
            "flag_upper: FALSE\n"
            "score: 42\n"
            "weight: 3.50\n"
            'code: "007"\n'
            'flag_quoted: "true"\n'
            "---\n"
            "# Zadanie\n"
        )
        props_order = [
            "dq",
            "sq",
            "esc",
            "apos",
            "plain",
            "empty_dq",
            "empty_sq",
            "empty_null",
            "empty_tilde",
            "flag",
            "flag_upper",
            "score",
            "weight",
            "code",
            "flag_quoted",
        ]
        props_yaml = "views:\n  - type: table\n    name: Props\n    order:\n" + "".join(
            f"      - {k}\n" for k in props_order
        )
        rv2, bv2, rs2, bs2 = open_pair(
            rust_lib,
            blood_lib,
            tmp,
            "bases_savecells",
            {fm_page: fm_note, "props.base": props_yaml},
        )
        try:
            def eval_row_values(is_rust: bool) -> list[str]:
                ev = (rs2 if is_rust else bs2).call("bases.evaluate", {"path": "props.base"})
                assert ev.ok, f"bases.evaluate failed (rust={is_rust}): {ev}"
                rows = ev.payload["result"]["rows"] if is_rust else ev.payload["rows"]
                row = next(r for r in rows if r["path"] == fm_page)
                return [c["text"] if is_rust else c["display"] for c in row["cells"]]

            expected_initial = [
                "todo",
                "żółć",
                'a "b"',
                "it's ok",
                "ąćęłńóśźż",
                "",
                "",
                "",
                "",
                "true",
                "false",
                "42",
                "3.5",
                "007",
                "true",
            ]
            assert_eq("bases.evaluate initial Rust vs expected", expected_initial, eval_row_values(True))
            assert_eq("bases.evaluate initial Blood vs expected", expected_initial, eval_row_values(False))

            def save_cell_pair(key: str, value: str, expected: str) -> tuple[bool, str, bool, str]:
                r_res = rs2.call(
                    "bases.saveCells",
                    {
                        "cells": [
                            {
                                "rowPageId": fm_page,
                                "property": key,
                                "value": value,
                                "expectedValue": expected,
                            }
                        ]
                    },
                )
                assert r_res.ok, f"Rust bases.saveCells envelope failed for {key}: {r_res}"
                r_cell = r_res.payload["results"][0]
                b_res = bs2.call(
                    "bases.saveCells",
                    {"pageId": fm_page, "key": key, "value": value, "expectedValue": expected},
                )
                return bool(r_cell["ok"]), str(r_cell.get("code") or ""), b_res.ok, b_res.error_code

            # Raw quoted and genuinely stale expectedValue must both fail with conflict, leaving disk untouched.
            for key, value, bad_expected in [
                ("dq", "done", '"todo"'),
                ("dq", "done", "in_progress"),
                ("sq", "x", "'żółć'"),
                ("plain", "x", "inne"),
                ("score", "99", "1"),
                ("flag", "false", "false"),
            ]:
                r_ok, r_code, b_ok, b_code = save_cell_pair(key, value, bad_expected)
                assert_eq(f"bases.saveCells reject ok ({key}={bad_expected})", r_ok, b_ok)
                assert_eq(f"bases.saveCells reject code ({key}={bad_expected})", r_code, b_code)
                assert not r_ok and r_code == "conflict"
                assert (rv2 / fm_page).read_text("utf-8") == fm_note
                assert (bv2 / fm_page).read_text("utf-8") == fm_note

            # Unquoted display values from bases.evaluate must succeed in both Rust and Blood.
            updates = [
                ("dq", "done", "todo"),
                ("sq", "ąćęłńóśźż", "żółć"),
                ("esc", "nowy", 'a "b"'),
                ("apos", "fine", "it's ok"),
                ("plain", "zażółć", "ąćęłńóśźż"),
                ("empty_dq", "v1", ""),
                ("empty_sq", "v2", ""),
                ("empty_null", "v3", ""),
                ("empty_tilde", "v4", ""),
                ("flag", "false", "true"),
                ("flag_upper", "true", "false"),
                ("score", "43", "42"),
                ("weight", "4", "3.5"),
                ("code", "008", "007"),
                ("flag_quoted", "false", "true"),
            ]
            for key, value, expected in updates:
                r_ok, r_code, b_ok, b_code = save_cell_pair(key, value, expected)
                assert_eq(f"bases.saveCells accept ok ({key})", r_ok, b_ok)
                assert_eq(f"bases.saveCells accept code ({key})", r_code, b_code)
                assert r_ok, f"bases.saveCells failed for {key}: rust=({r_ok},{r_code}) blood=({b_ok},{b_code})"

            expected_after = [u[1] for u in updates]
            assert_eq("bases.evaluate after saveCells Rust", expected_after, eval_row_values(True))
            assert_eq("bases.evaluate after saveCells Blood", expected_after, eval_row_values(False))

            # Subsequent stale update must conflict while matching Polish update succeeds.
            r_ok, r_code, b_ok, b_code = save_cell_pair("dq", "reopen", "todo")
            assert_eq("bases.saveCells post-update stale ok", r_ok, b_ok)
            assert_eq("bases.saveCells post-update stale code", r_code, b_code)
            assert not r_ok and r_code == "conflict"

            r_ok, r_code, b_ok, b_code = save_cell_pair("sq", "gotowe", "ąćęłńóśźż")
            assert_eq("bases.saveCells post-update Polish ok", r_ok, b_ok)
            assert_eq("bases.saveCells post-update Polish code", r_code, b_code)
            assert r_ok
        finally:
            rs2.close()
            bs2.close()

        print("PASS [2/4]: bases.save onlyNew/FNV-1a64 CAS & bases.saveCells YAML unquoting parity exact (Rust & Blood)")
    finally:
        rs.close()
        bs.close()


def test_bookmarks_parity(rust_lib: ctypes.CDLL, blood_lib: ctypes.CDLL, tmp: pathlib.Path) -> None:
    fixtures = {"Zażółć.md": "# Zażółć gęślą jaźń\n"}
    rv, bv, rs, bs = open_pair(rust_lib, blood_lib, tmp, "bookmarks", fixtures)
    try:
        # 1. Corrupt bookmarks.json -> BOTH refuse list & save with store_unreadable, bytes untouched.
        for bad in ["{corrupt", "[]", '{"items":"not-array"}', '{"items":[{"id":"g","type":"group","title":"G","items":"bad"}]}']:
            (rv / ".brulion").mkdir(parents=True, exist_ok=True)
            (bv / ".brulion").mkdir(parents=True, exist_ok=True)
            (rv / ".brulion/bookmarks.json").write_text(bad, encoding="utf-8")
            (bv / ".brulion/bookmarks.json").write_text(bad, encoding="utf-8")
            rl = rs.call("bookmarks.list", {})
            bl = bs.call("bookmarks.list", {"canonical": True})
            assert_eq(f"bookmarks.list corrupt ok ({bad})", rl.ok, bl.ok)
            assert_eq(f"bookmarks.list corrupt code ({bad})", rl.error_code, bl.error_code)
            assert rl.error_code == "store_unreadable"

            rsv = rs.call("bookmarks.save", {"items": [{"id": "x", "kind": "file", "title": "X", "path": "X.md"}]})
            bsv = bs.call("bookmarks.save", {"canonical": True, "items": [{"id": "x", "kind": "file", "title": "X", "path": "X.md"}]})
            assert_eq(f"bookmarks.save corrupt ok ({bad})", rsv.ok, bsv.ok)
            assert_eq(f"bookmarks.save corrupt code ({bad})", rsv.error_code, bsv.error_code)
            assert rsv.error_code == "store_unreadable"
            assert (rv / ".brulion/bookmarks.json").read_text("utf-8") == bad
            assert (bv / ".brulion/bookmarks.json").read_text("utf-8") == bad

        # 2. .obsidian/bookmarks.json fallback when .brulion/bookmarks.json is absent.
        (rv / ".brulion/bookmarks.json").unlink()
        (bv / ".brulion/bookmarks.json").unlink()
        obs_json = json.dumps({"items": [{"id": "ob1", "type": "file", "title": "Zażółć", "path": "Zażółć.md"}]}, ensure_ascii=False)
        seed_vault(rv, {".obsidian/bookmarks.json": obs_json})
        seed_vault(bv, {".obsidian/bookmarks.json": obs_json})
        r_obs = rs.call("bookmarks.list", {})
        b_obs = bs.call("bookmarks.list", {"canonical": True})
        assert r_obs.ok and b_obs.ok
        assert_eq("bookmarks .obsidian fallback", r_obs.payload["items"], b_obs.payload["items"])

        # 3. 3-way merge parity with unknown root field, unknown item field, non-object entry, and group-delete rescue.
        disk_ext = {
            "customRoot": 42,
            "items": [
                {"id": "a", "type": "file", "title": "Alpha", "path": "A.md", "color": "coral"},
                {
                    "id": "grp",
                    "type": "group",
                    "title": "Grupa",
                    "items": [
                        {"id": "c1", "type": "file", "title": "Child 1", "path": "C1.md"},
                        {"id": "c_ext", "type": "file", "title": "Żółw Ext", "path": "ExtC.md"},
                    ],
                },
                {"id": "ext", "type": "file", "title": "External", "path": "Ext.md"},
                "unknown-entry",
            ],
        }
        disk_text = json.dumps(disk_ext, ensure_ascii=False)
        (rv / ".brulion/bookmarks.json").write_text(disk_text, encoding="utf-8")
        (bv / ".brulion/bookmarks.json").write_text(disk_text, encoding="utf-8")
        merge_params = {
            "baseItems": [
                {"id": "a", "kind": "file", "title": "Alpha", "path": "A.md"},
                {
                    "id": "grp",
                    "kind": "group",
                    "title": "Grupa",
                    "items": [{"id": "c1", "kind": "file", "title": "Child 1", "path": "C1.md"}],
                },
            ],
            "items": [
                {"id": "a", "kind": "file", "title": "Alpha Renamed ąćęłńóśźż", "path": "A.md"},
                {"id": "b", "kind": "file", "title": "Beta", "path": "B.md"},
            ],
        }
        r_m = rs.call("bookmarks.save", merge_params)
        b_m = bs.call("bookmarks.save", {"canonical": True, **merge_params})
        assert r_m.ok and b_m.ok, f"bookmarks 3-way merge failed: rust={r_m} blood={b_m}"
        assert_eq("bookmarks 3-way merge items", r_m.payload["items"], b_m.payload["items"])

        r_disk = json.loads((rv / ".brulion/bookmarks.json").read_text("utf-8"))
        b_disk = json.loads((bv / ".brulion/bookmarks.json").read_text("utf-8"))
        assert_eq("bookmarks disk customRoot", r_disk["customRoot"], b_disk["customRoot"])
        assert_eq("bookmarks disk preserved item color", r_disk["items"][0]["color"], b_disk["items"][0]["color"])
        assert "unknown-entry" in r_disk["items"] and "unknown-entry" in b_disk["items"]

        # 4. Persistence across fresh session reopen.
        rs2 = RustSession(rust_lib, rv.parent / "cfg", rv.parent / "data")
        bs2 = BloodSession(blood_lib, bv.parent / "cfg", bv.parent / "data")
        try:
            assert rs2.call("vault.open", {"path": str(rv)}).ok
            assert bs2.call("vault.open", {"path": str(bv)}).ok
            rr = rs2.call("bookmarks.list", {})
            br = bs2.call("bookmarks.list", {"canonical": True})
            assert rr.ok and br.ok
            assert_eq("bookmarks reopen parity", rr.payload["items"], br.payload["items"])
        finally:
            rs2.close()
            bs2.close()
        print("PASS [3/4]: bookmarks store_unreadable, fallback, 3-way merge & reopen parity exact (Rust & Blood)")
    finally:
        rs.close()
        bs.close()


def test_core_domain_and_tcb_parity(rust_lib: ctypes.CDLL, blood_lib: ctypes.CDLL, tmp: pathlib.Path) -> None:
    fixtures = {
        "Nawyki.md": "---\ntags: [nawyki, zdrowie]\n---\n# Nawyki\n- [x] Bieganie #nawyki\n- [ ] Czytanie ąćęłńóśźż\n",
        "Trening.md": "# Trening\n- Przysiad 100 kg x 5\n",
    }
    rv, bv, rs, bs = open_pair(rust_lib, blood_lib, tmp, "domain", fixtures)
    try:
        # 1. Exact contract parity on shared pure-domain RPCs (Polish UTF-8)
        for method, params in [
            ("writing.diff", {"before": "Zażółć gęślą starą jaźń", "after": "Zażółć gęślą nową jaźń"}),
            ("editor.inputRule", {"text": "- [ ] Zadanie ąćęłńóśźż", "cursor": 6}),
            (
                "editor.pasteHtml",
                {
                    "html": "<p>Hello <strong>world</strong> &amp; <mark>zażółć</mark></p><script>alert(1)</script>",
                    "text": "Hello world & zażółć",
                },
            ),
            ("io.formats", {"language": "pl"}),
            ("tags.list", {}),
        ]:
            ro = rs.call(method, params)
            bo = bs.call(method, {"canonical": True, **params})
            assert_eq(f"{method} ok", ro.ok, bo.ok)
            assert ro.ok, f"{method} failed: rust={ro} blood={bo}"
            assert_eq(f"{method} payload", ro.payload, bo.payload)

        # 2. QR encoding canonical envelope parity (exact PageQrResult + bit-for-bit ISO 18004) on Polish UTF-8 payloads
        for qr_params in [
            {"text": "https://brulion.app/zażółć"},
            {"text": "Zażółć gęślą jaźń ąćęłńóśźż", "title": "  Notatka QR  "},
        ]:
            r_qr = rs.call("qr.encode", qr_params)
            b_qr = bs.call("qr.encode", {"canonical": True, **qr_params})
            assert r_qr.ok and b_qr.ok, f"qr.encode failed: rust={r_qr} blood={b_qr}"
            assert_eq(f"qr.encode canonical payload ({qr_params})", r_qr.payload, b_qr.payload)

        # 3. Mutating domain RPCs (habits + gym + tasks) with Polish UTF-8 execute cleanly without traps.
        r_hc = rs.call("habits.create", {"name": "Czytanie ąćęłńóśźż", "writeToMarkdown": True})
        b_hc = bs.call("habits.create", {"name": "Czytanie ąćęłńóśźż", "schedule": "daily"})
        assert r_hc.ok, f"Rust habits.create failed: {r_hc}"
        assert b_hc.ok, f"Blood habits.create failed: {b_hc}"
        r_hs = rs.call("habits.summary", {})
        b_hs = bs.call("habits.summary", {})
        assert r_hs.ok and b_hs.ok, f"habits.summary failed: rust={r_hs} blood={b_hs}"
        assert "Czytanie ąćęłńóśźż" in json.dumps(r_hs.payload, ensure_ascii=False)
        assert "Czytanie ąćęłńóśźż" in json.dumps(b_hs.payload, ensure_ascii=False)
        assert bs.call("habits.log", {"name": "Czytanie ąćęłńóśźż", "date": "2026-12-26", "value": "20m"}).ok
        assert bs.call("habits.toggle", {"name": "Czytanie ąćęłńóśźż", "date": "2026-12-26"}).ok

        b_gset = bs.call(
            "gym.logSet",
            {"exercise": "Przysiad ze sztangą", "weightKg": 100.0, "reps": 5, "sets": 3, "date": "2026-12-26"},
        )
        assert b_gset.ok, f"Blood gym.logSet failed: {b_gset}"
        b_gsum = bs.call("gym.summary", {})
        assert b_gsum.ok and b_gsum.payload.get("session_count", 0) >= 1, f"Blood gym.summary: {b_gsum}"

        b_hab = bs.call("tasks.list", {})
        assert b_hab.ok, f"Blood tasks.list failed: {b_hab}"

        # 3b. spell.checkBatch parity: valid Polish batch shape + 256-item & 512 KiB invalid_params bounds.
        batch_params = {
            "texts": ["Zażółć gęślą błędnyy", "   ", "x 🚀 błędnyy"],
            "languages": ["pl", "en"],
        }
        r_sb = rs.call("spell.checkBatch", batch_params)
        b_sb = bs.call("spell.checkBatch", batch_params)
        assert r_sb.ok and b_sb.ok, f"spell.checkBatch failed: rust={r_sb} blood={b_sb}"
        for k in ("enabled", "languages", "results", "dictionaryWords"):
            assert k in r_sb.payload and k in b_sb.payload, f"spell.checkBatch missing key {k}: rust={r_sb} blood={b_sb}"
        assert_eq("spell.checkBatch languages", r_sb.payload["languages"], b_sb.payload["languages"])
        assert_eq("spell.checkBatch results len", len(r_sb.payload["results"]), len(b_sb.payload["results"]))
        assert_eq("spell.checkBatch blank item", b_sb.payload["results"][1], [])
        assert any(m.get("word") == "błędnyy" and m.get("from") == 13 and m.get("to") == 20 for m in b_sb.payload["results"][0]), (
            f"Blood spell.checkBatch missing Polish UTF-16 mark: {b_sb.payload}"
        )
        assert any(m.get("word") == "błędnyy" and m.get("from") == 5 and m.get("to") == 12 for m in b_sb.payload["results"][2]), (
            f"Blood spell.checkBatch missing emoji UTF-16 mark: {b_sb.payload}"
        )

        over_items = {"texts": ["a"] * 257}
        r_oi = rs.call("spell.checkBatch", over_items)
        b_oi = bs.call("spell.checkBatch", over_items)
        assert not r_oi.ok and r_oi.error_code == "invalid_params", f"Rust >256 items expected invalid_params: {r_oi}"
        assert not b_oi.ok and b_oi.error_code == "invalid_params", f"Blood >256 items expected invalid_params: {b_oi}"

        over_bytes = {"texts": ["a" * (512 * 1024 + 1)]}
        r_ob = rs.call("spell.checkBatch", over_bytes)
        b_ob = bs.call("spell.checkBatch", over_bytes)
        assert not r_ob.ok and r_ob.error_code == "invalid_params", f"Rust >512 KiB expected invalid_params: {r_ob}"
        assert not b_ob.ok and b_ob.error_code == "invalid_params", f"Blood >512 KiB expected invalid_params: {b_ob}"

        # 4. Audited Rust TCB methods MUST stay fail-closed (`delegate_rust_ffi`) in Blood.
        for tcb_method in [
            "encryption.status",
            "encryption.unlockNote",
            "encryption.encryptNote",
            "lock.status",
            "lock.unlock",
        ]:
            bo = bs.call(tcb_method, {})
            assert not bo.ok and bo.error_code == "delegate_rust_ffi", (
                f"Blood MUST fail closed with delegate_rust_ffi on TCB method {tcb_method}, got {bo}"
            )
        print("PASS [4/4]: core domain, Polish UTF-8, spell.checkBatch, habits/gym/tasks, and Rust TCB pin parity passed")
    finally:
        rs.close()
        bs.close()


def main() -> int:
    parser = argparse.ArgumentParser(description="Rust <-> Blood differential parity test suite")
    parser.add_argument("--rust-lib", required=True, help="Path to libbrulion_platform_ffi.so")
    parser.add_argument("--blood-lib", required=True, help="Path to libbrulion_blood.so")
    args = parser.parse_args()

    rust_lib = load_rust_lib(os.path.abspath(args.rust_lib))
    blood_lib = load_blood_lib(os.path.abspath(args.blood_lib))
    try:
        with tempfile.TemporaryDirectory(prefix="brulion-diff-parity-") as td:
            tmp = pathlib.Path(td)
            test_encrypted_siblings(rust_lib, blood_lib, tmp)
            test_bases_cas_parity(rust_lib, blood_lib, tmp)
            test_bookmarks_parity(rust_lib, blood_lib, tmp)
            test_core_domain_and_tcb_parity(rust_lib, blood_lib, tmp)
    finally:
        blood_lib.blood_thread_leave()

    print("PASS: All 4 Rust <-> Blood differential parity suites succeeded!")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
