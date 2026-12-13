#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Writes a minimal, unsigned Android package for tests/scripts/tst_fdroid_repo.sh.

The package holds a binary AndroidManifest.xml (package, versionCode, versionName, uses-sdk and an
application without code) and one native library of the given ABI: all `fdroid update` and
apksigner read from an APK. It is not an app; nothing in it runs. Standard library only.

Usage: fdroid-fixture-apk.py OUT.apk PACKAGE VERSION_CODE VERSION_NAME ABI
"""

import struct
import sys
import zipfile

ANDROID_NS = "http://schemas.android.com/apk/res/android"
NONE = 0xFFFFFFFF
# Attributes of the android: namespace with their resource ids; their names open the string pool,
# in this order (the resource map names the pool's first strings).
ATTRIBUTES = {
    "versionCode": 0x0101021B,
    "versionName": 0x0101021C,
    "minSdkVersion": 0x0101020C,
    "targetSdkVersion": 0x01010270,
    "label": 0x01010001,
    "hasCode": 0x0101000C,
}
TYPE_STRING, TYPE_INT, TYPE_BOOLEAN = 0x03, 0x10, 0x12


def chunk(kind: int, header: bytes, body: bytes = b"") -> bytes:
    header_size = 8 + len(header)
    return struct.pack("<HHI", kind, header_size, header_size + len(body)) + header + body


class Manifest:
    def __init__(self) -> None:
        self.strings: list[str] = list(ATTRIBUTES)
        self.nodes = b""

    def string(self, text: str) -> int:
        if text not in self.strings:
            self.strings.append(text)
        return self.strings.index(text)

    def start(self, name: str, attributes: list[tuple[str, str, object]]) -> None:
        """attributes: (namespace or "", name, value) with a str, bool or int value."""
        body = struct.pack("<IIHHHHHH", NONE, self.string(name), 20, 20, len(attributes), 0, 0, 0)
        for namespace, attribute, value in attributes:
            raw = NONE
            if isinstance(value, bool):
                kind, data = TYPE_BOOLEAN, NONE if value else 0
            elif isinstance(value, int):
                kind, data = TYPE_INT, value
            else:
                kind, data = TYPE_STRING, self.string(str(value))
                raw = data
            body += struct.pack(
                "<IIIHBBI",
                self.string(namespace) if namespace else NONE,
                self.string(attribute),
                raw,
                8,
                0,
                kind,
                data,
            )
        self.nodes += chunk(0x0102, struct.pack("<II", 1, NONE), body)

    def end(self, name: str) -> None:
        self.nodes += chunk(0x0103, struct.pack("<II", 1, NONE), struct.pack("<II", NONE, self.string(name)))

    def namespace(self, kind: int) -> bytes:
        body = struct.pack("<II", self.string("android"), self.string(ANDROID_NS))
        return chunk(kind, struct.pack("<II", 1, NONE), body)

    def binary(self) -> bytes:
        start, end = self.namespace(0x0100), self.namespace(0x0101)
        data, offsets = b"", b""
        for text in self.strings:
            offsets += struct.pack("<I", len(data))
            encoded = text.encode("utf-16-le")
            data += struct.pack("<H", len(encoded) // 2) + encoded + b"\0\0"
        data += b"\0" * (-len(data) % 4)
        pool = chunk(0x0001, struct.pack("<IIIII", len(self.strings), 0, 0, 28 + len(offsets), 0), offsets + data)
        resources = chunk(0x0180, b"", b"".join(struct.pack("<I", i) for i in ATTRIBUTES.values()))
        return chunk(0x0003, b"", pool + resources + start + self.nodes + end)


def main() -> int:
    if len(sys.argv) != 6:
        print(__doc__, file=sys.stderr)
        return 2
    out, package, version_code, version_name, abi = sys.argv[1:]
    manifest = Manifest()
    manifest.start(
        "manifest",
        [
            (ANDROID_NS, "versionCode", int(version_code)),
            (ANDROID_NS, "versionName", version_name),
            ("", "package", package),
        ],
    )
    manifest.start("uses-sdk", [(ANDROID_NS, "minSdkVersion", 24), (ANDROID_NS, "targetSdkVersion", 36)])
    manifest.end("uses-sdk")
    manifest.start("application", [(ANDROID_NS, "label", "Brulion"), (ANDROID_NS, "hasCode", False)])
    manifest.end("application")
    manifest.end("manifest")
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as apk:
        apk.writestr("AndroidManifest.xml", manifest.binary())
        apk.writestr(f"lib/{abi}/libbrulion.so", f"not a library ({abi}, {version_name})\n".encode())
    return 0


if __name__ == "__main__":
    sys.exit(main())
