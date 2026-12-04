#!/usr/bin/env python3
# The pictures tests/decode.rs decodes and what Pillow (libpng, libjpeg-turbo, libwebp — the
# libraries the C++ decoder and Qt's readers use) decodes them to: the oracle of
# tst_atrament_imagedecode, whose reference was QImage. Each reference is the decoded picture
# turned upright by its EXIF orientation, premultiplied as qPremultiply rounds, written as a PNG
# of those RGBA bytes ("ref-<name>.png"); a fitted one is scaled by area averaging (Pillow's BOX).
#
#   nix shell --impure --expr 'let p = (builtins.getFlake "nixpkgs").legacyPackages.x86_64-linux;
#     in p.python3.withPackages (ps: [ps.pillow])' -c python3 make-fixtures.py
import io, os, struct, zlib
from PIL import Image, ImageOps

HERE = os.path.dirname(os.path.abspath(__file__))


def sample(w, h, translucent):
    im = Image.new("RGBA", (w, h))
    im.putdata([(x * 255 // max(1, w - 1), y * 255 // max(1, h - 1), (x * y) % 256,
                 (x + 2 * y) % 256 if translucent else 255) for y in range(h) for x in range(w)])
    return im


def quadrants(w, h):
    im = Image.new("RGB", (w, h))
    px = im.load()
    for y in range(h):
        for x in range(w):
            top, left = y < h // 2, x < w // 2
            c = (255, 0, 0) if top and left else (0, 255, 0) if top else (0, 0, 255) if left else (255, 255, 255)
            if x < w // 8 and y < h // 8:
                c = (0, 0, 0)
            px[x, y] = c
    return im


def written(im, fmt, **kw):
    b = io.BytesIO()
    im.save(b, fmt, **kw)
    return b.getvalue()


def png16(im):
    """A 16-bit RGBA PNG of `im` (each 8-bit value v as v·257 + a little, so the low byte counts)."""
    w, h = im.size
    raw = b""
    for y in range(h):
        raw += b"\0"
        for x in range(w):
            r, g, b, a = im.getpixel((x, y))
            raw += struct.pack(">4H", *[min(65535, v * 257 + (x * 37 + y * 11) % 200) for v in (r, g, b, a)])

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 16, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


def with_exif(jpeg, orientation):
    tiff = b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0" + bytes([orientation]) + bytes(7)
    payload = b"Exif\0\0" + tiff
    n = len(payload) + 2
    return jpeg[:2] + b"\xff\xe1" + bytes([n >> 8, n & 0xff]) + payload + jpeg[2:]


def premultiplied(im):
    im = im.convert("RGBA")
    out = []
    for r, g, b, a in im.get_flattened_data():
        if a != 255:
            def m(v):
                t = v * a
                return (t + (t >> 8) + 0x80) >> 8
            r, g, b = m(r), m(g), m(b)
        out.append((r, g, b, a))
    o = Image.new("RGBA", im.size)
    o.putdata(out)
    return o


def decoded(data, side=0):
    im = Image.open(io.BytesIO(data))
    im.load()
    im = ImageOps.exif_transpose(im)
    im = premultiplied(im)
    if side and max(im.size) > side:
        w, h = im.size
        if w >= h:
            size = (side, max(1, h * side // w))
        else:
            size = (max(1, w * side // h), side)
        # (Premultiplied bytes averaged as they are: Pillow's BOX on RGBA would premultiply again.)
        bands = [b.resize(size, Image.BOX) for b in im.split()]
        im = Image.merge("RGBA", bands)
    return im


def png16_decoded(im):
    # The 16-bit values taken to 8 bits as Qt and libpng's simplified reader do (÷257, rounded).
    w, h = im.size
    out = Image.new("RGBA", (w, h))
    out.putdata([tuple((min(65535, v * 257 + (x * 37 + y * 11) % 200) * 255 + 32767) // 65535
                       for v in im.getpixel((x, y))) for y in range(h) for x in range(w)])
    return premultiplied(out)


def save(name, data, ref):
    with open(os.path.join(HERE, name), "wb") as f:
        f.write(data)
    stem = name.rsplit(".", 1)[0]
    ref.save(os.path.join(HERE, "ref-" + stem + ".png"))


def main():
    for f in os.listdir(HERE):
        if f.endswith((".png", ".jpg", ".webp")):
            os.remove(os.path.join(HERE, f))
    # pngExactly's rows.
    cases = {
        "opaque": sample(33, 21, False),
        "translucent": sample(33, 21, True),
        "grey": sample(17, 9, False).convert("L"),
        "palette": quadrants(16, 16).convert("P"),
        "one": sample(1, 1, True),
    }
    for name, im in cases.items():
        data = written(im, "PNG")
        save("png-" + name + ".png", data, decoded(data))
    s16 = sample(17, 9, True)
    save("png-16bit.png", png16(s16), png16_decoded(s16))
    # pngFitted: 64 × 40 at 16.
    data = written(sample(64, 40, True), "PNG")
    save("png-fit.png", data, decoded(data))
    with open(os.path.join(HERE, "ref-png-fit-16.png"), "wb") as f:
        decoded(data, 16).save(f, "PNG")
    # jpegAsQt: each orientation, and fitted.
    base = written(quadrants(400, 240), "JPEG", quality=95)
    for o in range(1, 9):
        data = with_exif(base, o)
        save("jpeg-o%d.jpg" % o, data, decoded(data))
    for o, side in ((1, 50), (6, 70), (1, 333)):
        data = with_exif(base, o)
        decoded(data, side).save(os.path.join(HERE, "ref-jpeg-o%d-%d.png" % (o, side)))
    # jpegKinds: grey and Adobe's CMYK.
    data = written(sample(40, 30, False).convert("L"), "JPEG", quality=95)
    save("jpeg-grey.jpg", data, decoded(data))
    data = written(quadrants(40, 30).convert("CMYK"), "JPEG", quality=95)
    save("jpeg-cmyk.jpg", data, decoded(data))
    # brokenTruncatedHuge's and severalThreadsAtOnce's JPEGs.
    data = written(quadrants(64, 48), "JPEG", quality=75)
    save("jpeg-small.jpg", data, decoded(data))
    data = with_exif(written(quadrants(300, 200), "JPEG", quality=75), 6)
    save("jpeg-threads.jpg", data, decoded(data))
    # webpAsQt: lossless and lossy.
    data = written(sample(48, 32, True), "WEBP", lossless=True, quality=100)
    save("webp-lossless.webp", data, decoded(data))
    data = written(quadrants(120, 80), "WEBP", quality=80)
    save("webp-lossy.webp", data, decoded(data))


main()
