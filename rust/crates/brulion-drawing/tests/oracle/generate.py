#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt: inputs of the drawing module's LZ-String, palette and freehand
outline, and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

Each line of the fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer
(`oracle.cpp` and `tests/qt_oracle.rs` share the format). The corpus (seeded): strokes of every
length, shape, pressure and width (dots, lines, zigzags with sharp corners, spirals, jitter,
duplicates, huge and tiny coordinates); numbers around rounding ties; texts for LZ-String (ASCII,
Polish, emoji, lone surrogates, repetitive, every unit) and broken base64; colours good and bad.
"""
import hashlib
import math
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")
rng = random.Random(20261204)
F = "\x1f"


def fmt(v):
    return repr(v)


def stroke():
    kind = rng.randrange(7)
    n = rng.choice([0, 1, 2, 3, 5, 10, 40, 150])
    pts = []
    x, y = rng.uniform(-500, 500), rng.uniform(-500, 500)
    for i in range(n):
        if kind == 0:
            x += rng.uniform(0, 8); y += rng.uniform(-2, 2)
        elif kind == 1:
            x += 10 if (i // 5) % 2 == 0 else -10; y += 3
        elif kind == 2:
            a = i * 0.3; x = 100 + math.cos(a) * a * 3; y = 100 + math.sin(a) * a * 3
        elif kind == 3:
            pass  # duplicates
        elif kind == 4:
            x += rng.choice([0.001, 0.5, 30, -30]); y += rng.choice([0.001, 0.5, 30, -30])
        elif kind == 5:
            x, y = rng.uniform(-1e6, 1e6), rng.uniform(-1e6, 1e6)
        else:
            x += rng.gauss(0, 3); y += rng.gauss(0, 3)
        p = rng.choice([0.5, rng.random(), 0.0, 1.0, 1.7, -0.3])
        pts.append(f"{fmt(round(x, rng.choice([0, 2, 6])))},{fmt(round(y, 2))},{fmt(p)}")
    if rng.random() < 0.05 and pts:
        pts.insert(rng.randrange(len(pts)), "nan,1,0.5")
    width = rng.choice([1, 2, 4, 0.5, 8, 0, 0.1])
    return F.join([fmt(width), rng.choice("01"), rng.choice("01")] + pts)


def units_hex(units):
    return "".join(f"{u:04x}" for u in units)


def text_units():
    kind = rng.randrange(6)
    n = rng.choice([0, 1, 2, 5, 50, 400])
    if kind == 0:
        s = "".join(rng.choice("abc ") for _ in range(n))
    elif kind == 1:
        s = "".join(rng.choice("Zażółć gęślą jaźń{}\":,[]0123456789") for _ in range(n))
    elif kind == 2:
        s = "".join(rng.choice(["😀", "👍", "🦕", "a"]) for _ in range(n))
    elif kind == 3:
        return [rng.randrange(65536) for _ in range(n)]
    elif kind == 4:
        return [rng.choice([0xD800, 0xDC00, 0xD83D, 0x41, 0xFFFF, 0]) for _ in range(n)]
    else:
        s = '{"type":"excalidraw","version":2,"elements":[' + ",".join(
            '{"id":"s%d","points":[[%d,%d]]}' % (i, i, i * 2) for i in range(n // 10)) + "]}"
    u = s.encode("utf-16-be")
    return [u[i] << 8 | u[i + 1] for i in range(0, len(u), 2)]


B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/="

COLORS = ["#ffffff", "#000000", "#1f2430", "#1e1e1e", "#2f6fdd", "#e03131", "#2f9e44", "#f08c00", "#7048e8",
          "#c9d3e0", "#ffd43b", "#535a6a", "#f8f9fa", "#fff", "#1F2430", " #1f2430 ", "#1f243080", "#1f2430ff",
          "red", "#12", "", "#gggggg", "#1f24", "url(javascript:x)", "#ffffff;fill:red", "#żółć12", "#fff9db",
          "#ffffff80", "#FFFFFF00", "#00000001", "transparent", "#12345", "#868e96", "#1a2a4a", "#dbe4ff",
          "#８８８", "\t#abc\n", "#ABCDEF12"]


def corpus():
    items = []
    for _ in range(700):
        items.append(("outline", stroke()))
    for v in [12.0, 3.14159, 2.5, -0.126, -0.001, 123456.789, 0.005, 0.015, 0.025, 1.005, 2.675, -2.675, 0.125,
              0.375, 1e-7, -1e-7, 1e15, 123.455, 0.0, -0.0, 0.5, -0.5, 1.5, 2.5e-3, 9.995, 99.995]:
        items.append(("number", repr(v)))
    for _ in range(200):
        items.append(("number", repr(round(rng.uniform(-1000, 1000), rng.choice([2, 3, 4, 6])))))
    for _ in range(400):
        items.append(("lz", units_hex(text_units())))
    for _ in range(200):
        s = "".join(rng.choice(B64 + " \n-!ą") for _ in range(rng.randint(0, 40)))
        items.append(("lzd", s + F + str(rng.choice([32 * 1024 * 1024, 5, 0, 100]))))
    for c in COLORS:
        items.append(("color", c))
    for _ in range(150):
        items.append(("color", "#" + "".join(rng.choice("0123456789abcdefABCDEF") for _ in range(rng.choice([3, 6, 8])))))
    return [(m, t.encode("utf-8")) for m, t in items]


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    items = corpus()
    data = "".join(f"{mode} {inp.hex()}\n" for mode, inp in items).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    if dump:
        os.makedirs(dump, exist_ok=True)
    with open(OUT, "w", encoding="ascii") as f:
        for i, ((mode, inp), answer) in enumerate(zip(items, lines)):
            raw = bytes.fromhex(answer)
            f.write(f"{mode}\t{inp.hex()}\t{hashlib.sha256(raw).hexdigest()}\n")
            if dump:
                with open(os.path.join(dump, f"{i:04}.txt"), "wb") as d:
                    d.write(raw)
    print(len(items), "inputs")


if __name__ == "__main__":
    main()
