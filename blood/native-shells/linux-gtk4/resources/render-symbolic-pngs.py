#!/usr/bin/env python3
"""Render GTK .symbolic.png icons from the canonical scalable/actions/*.svg sources.

GTK 4.14 (Ubuntu 24.04) skips SVG icons completely when gdk-pixbuf lacks the
optional librsvg2-common loader (pixbuf_supports_svg() == FALSE), while still
loading .symbolic.png icons natively via libpng. Bundling 16x16 and 16x16@2
(plus 48x48 for the lock cover) alongside scalable/actions/*.svg matches GTK
4.14's own /org/gtk/libgtk/icons/ layout and guarantees every icon resolves and
recolors across GTK 4.12 through 4.24+ with zero runtime SVG loader dependency.

GTK symbolic PNG encoding (gtk4-encode-symbolic-svg / gdktextureutils.c):
  - 8-bit RGBA PNG (color type 6)
  - Foreground-only monochrome glyphs have R=0, G=0, B=0, A=alpha.
  - Both GTK 4.14 (color matrix) and GTK 4.22+ (color matrix / alpha mask)
    recolor (0, 0, 0, A) directly to the active theme foreground color.
"""

from __future__ import annotations

import pathlib
import struct
import subprocess
import sys
import tempfile
import zlib

RESOURCES_DIR = pathlib.Path(__file__).resolve().parent
ICONS_DIR = RESOURCES_DIR / "icons"
SCALABLE_DIR = ICONS_DIR / "scalable" / "actions"
GRESOURCE_XML = RESOURCES_DIR / "brulion-icons.gresource.xml"

SIZES_ALL: tuple[tuple[str, int], ...] = (
    ("16x16", 16),
    ("16x16@2", 32),
)
EXTRA_48_ICONS: tuple[str, ...] = ("channel-secure-symbolic",)


def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)


def _decode_rgba_png(png_bytes: bytes) -> tuple[int, int, bytearray]:
    if png_bytes[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("Not a PNG stream")
    pos = 8
    width = height = 0
    bit_depth = color_type = 0
    idat = bytearray()
    while pos < len(png_bytes):
        length, ctype = struct.unpack(">I4s", png_bytes[pos : pos + 8])
        chunk = png_bytes[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, comp, filt, interlace = struct.unpack(
                ">IIBBBBB", chunk
            )
            if (bit_depth, color_type, comp, filt, interlace) != (8, 6, 0, 0, 0):
                raise ValueError(
                    f"Unsupported PNG format: depth={bit_depth} type={color_type} interlace={interlace}"
                )
        elif ctype == b"IDAT":
            idat.extend(chunk)
        elif ctype == b"IEND":
            break

    raw = zlib.decompress(bytes(idat))
    bpp = 4
    row_bytes = width * bpp
    stride = 1 + row_bytes
    if len(raw) != height * stride:
        raise ValueError(f"Unexpected decompressed PNG size: {len(raw)} != {height * stride}")

    pixels = bytearray(height * row_bytes)
    prev = bytearray(row_bytes)
    for y in range(height):
        ftype = raw[y * stride]
        row = bytearray(raw[y * stride + 1 : (y + 1) * stride])
        for i in range(row_bytes):
            a = row[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if ftype == 0:
                pass
            elif ftype == 1:
                row[i] = (row[i] + a) & 0xFF
            elif ftype == 2:
                row[i] = (row[i] + b) & 0xFF
            elif ftype == 3:
                row[i] = (row[i] + ((a + b) >> 1)) & 0xFF
            elif ftype == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                row[i] = (row[i] + pr) & 0xFF
            else:
                raise ValueError(f"Unsupported PNG filter {ftype}")
        prev = row
        pixels[y * row_bytes : (y + 1) * row_bytes] = row

    return width, height, pixels


def _encode_symbolic_png(width: int, height: int, rgba_pixels: bytearray) -> bytes:
    """Encode foreground-only RGBA pixels as canonical GTK .symbolic.png (0, 0, 0, A)."""
    row_bytes = width * 4
    raw = bytearray()
    nonzero_alpha = 0
    for y in range(height):
        raw.append(0)  # filter type None for deterministic minimal encoding
        base = y * row_bytes
        for x in range(width):
            alpha = rgba_pixels[base + x * 4 + 3]
            if alpha > 0:
                nonzero_alpha += 1
            raw.extend((0, 0, 0, alpha))

    if nonzero_alpha == 0:
        raise ValueError("Rendered symbolic icon is completely transparent")

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=9)
    return (
        b"\x89PNG\r\n\x1a\n"
        + _png_chunk(b"IHDR", ihdr)
        + _png_chunk(b"IDAT", idat)
        + _png_chunk(b"IEND", b"")
    )


def render_svg_to_symbolic_png(svg_path: pathlib.Path, out_path: pathlib.Path, px: int) -> None:
    with tempfile.NamedTemporaryFile(suffix=".png") as tmp:
        subprocess.run(
            [
                "rsvg-convert",
                "-w",
                str(px),
                "-h",
                str(px),
                "-f",
                "png",
                "-o",
                tmp.name,
                str(svg_path),
            ],
            check=True,
        )
        raw_png = pathlib.Path(tmp.name).read_bytes()

    width, height, pixels = _decode_rgba_png(raw_png)
    if (width, height) != (px, px):
        raise ValueError(f"{svg_path.name}: expected {px}x{px}, got {width}x{height}")

    symbolic_png = _encode_symbolic_png(width, height, pixels)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(symbolic_png)


def write_gresource_xml(svg_names: list[str]) -> None:
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        "<gresources>",
        '  <gresource prefix="/io/github/januszbit/brulion/icons">',
    ]
    for dir_name, _px in SIZES_ALL:
        for stem in svg_names:
            lines.append(f"    <file>{dir_name}/actions/{stem}.symbolic.png</file>")
    for stem in EXTRA_48_ICONS:
        lines.append(f"    <file>48x48/actions/{stem}.symbolic.png</file>")
    for stem in svg_names:
        lines.append(f"    <file>scalable/actions/{stem}.svg</file>")
    lines.append("  </gresource>")
    lines.append("</gresources>")
    GRESOURCE_XML.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    svgs = sorted(SCALABLE_DIR.glob("*-symbolic.svg"))
    if not svgs:
        print(f"error: no *-symbolic.svg files in {SCALABLE_DIR}", file=sys.stderr)
        return 1

    stems = [p.stem for p in svgs]
    count = 0
    for svg in svgs:
        for dir_name, px in SIZES_ALL:
            out = ICONS_DIR / dir_name / "actions" / f"{svg.stem}.symbolic.png"
            render_svg_to_symbolic_png(svg, out, px)
            count += 1
        if svg.stem in EXTRA_48_ICONS:
            out = ICONS_DIR / "48x48" / "actions" / f"{svg.stem}.symbolic.png"
            render_svg_to_symbolic_png(svg, out, 48)
            count += 1

    write_gresource_xml(stems)
    print(f"Rendered {count} .symbolic.png icons from {len(stems)} SVGs and updated {GRESOURCE_XML.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
