#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: inputs of the qr module and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNNN.txt`).

The corpus (seeded): texts and bytes of every length from 0 to 2953 and beyond (every version,
every error correction, every mask), every module of their codes; notes in Markdown and plain
text with titles, frontmatter, page properties, line breaks of every kind; texts of Polish, emoji
sequences, flags, combining marks, Hangul and Indic clusters cut into codes of many sizes.
"""
import gzip
import hashlib
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt.gz")
rng = random.Random(20261204)
F = "\x1f"

PIECES = ["a", "x", "Ala ma kota. ", "ż", "ą", "zażółć ", "🛒", "☕", "👨‍👩‍👧", "🇵🇱", "🏳️‍🌈", "ą",
          "é́", "한", "각", "क्ष", "न्‍द", "\n", "\r\n", "\r", " ", "\t", "#", "- ",
          "﻿", "ſ", "€", "́", "👍🏽", "🧑‍💻", "a‍b", "क्षि", "😀"]


# Qt 6.12's QTextBoundaryFinder (Grapheme) goes wrong in a text with a Devanagari consonant: it
# breaks inside surrogate pairs ("😀क": boundaries 1, 2, 3) and between CR and LF ("द\r\n": 1, 2,
# 3), so the C++ cuts an emoji or a line break in half there; and it pairs regional indicators
# wrongly after an emoji ("☕🇵🇱": 1, 3, 5 — a flag cut in half). Qt bugs the Rust does not copy
# (the crate's docs): the texts cut into codes have no Devanagari and no flags.
INDIC = {"क्ष", "न्‍द", "क्षि", "🇵🇱"}


def text(n, pieces=PIECES):
    out = ""
    while len(out.encode()) < n:
        out += rng.choice(pieces)
    return out


NOTES = ["- mleko\n- chleb\n", "# Lista na sobotę\n\n- mleko\n", "Lista\n=====\n\n- mleko\n", "## Sobota\n- mleko\n",
         "---\ntags: dom\n---\n- mleko\n", "---\ntags: dom\n---\n\n- mleko\n", "---\ntags: dom\n---\n# Plan\n",
         "tags:: dom\nicon:: 🛒\n\n- mleko\n", "- a\r\n- b\r\n", "- a\r- b\r", "﻿- a\n", "\n\n  \n- a\n\n\n  ",
         "\n    kod\n", "", "  \n\n\t\n", "---\ntags: dom\n---\n", "tags:: dom\n",
         "- mleko\n- [ ] chleb\n- [x] masło\n  - zagnieżdżone\n", "# Lista\n\nTekst **pogrubiony** i [[Strona|link]].\n",
         "---\na: b\n---\nTreść\n", "- zadanie ^abc123\n", "- Zobacz ((abc123)) i ((nieznany))\n",
         "- # Plan\n", "Tekst\n\n# Plan\n", "> cytat\n> dalej\n", "```\nkod\n```\n", "| a | b |\n|---|---|\n| 1 | 2 |\n",
         "1. jeden\n2. dwa\n", "- [ ] zadanie 📅 2026-11-20 #dom\n", "id:: 6512\n- a\n", "---\nbez końca\n- a\n"]
TITLES = ["", "Zakupy", "  Dwa\nwiersze  ", "T", "a\r\nb", "🛒 Lista", "# x", "   "]


def corpus():
    items = []
    lengths = list(range(0, 60)) + [rng.randrange(60, 2954) for _ in range(250)] + [2952, 2953, 2954, 3000, 5000]
    for n in lengths:
        if rng.random() < 0.5:
            items.append(("bytes", bytes(rng.randrange(256) for _ in range(n)).hex()))
        else:
            items.append(("bytes", (rng.choice([b"a", b"Z", b"0", b"\xff"]) * n).hex()))
    for _ in range(300):
        items.append(("enc", text(rng.choice([0, 3, 10, 30, 100, 300, 1000, 2000, 2950, 2960]))))
    for _ in range(800):
        parts = [rng.choice(NOTES) for _ in range(rng.randint(1, 3))]
        note = "".join(parts)
        if rng.random() < 0.3:
            note = note.replace("\n", rng.choice(["\r\n", "\r"]))
        items.append(("note", F.join([note, rng.choice(["0", "1"]), rng.choice(TITLES)])))
    for _ in range(600):
        size = rng.choice([0, 3, 50, 500, 3000, 6000, 9000, 20000])
        pieces = [p for p in PIECES if p not in INDIC]
        t = text(size, pieces)
        if rng.random() < 0.2:
            t = rng.choice(pieces) * (size // 2 + 1)
        items.append(("split", F.join([t, str(rng.choice([2953, 2953, 100, 1, 4, 5, 7, 50, 1000, 0]))])))
    return items


def run(oracle, items):
    data = "".join(f"{mode} {inp.encode('utf-8').hex()}\n" for mode, inp in items).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    return [bytes.fromhex(line) for line in lines]


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    items = corpus()
    answers = run(oracle, items)
    if dump:
        os.makedirs(dump, exist_ok=True)
    with gzip.open(OUT, "wt", encoding="ascii", compresslevel=9) as f:
        for i, ((mode, inp), raw) in enumerate(zip(items, answers)):
            f.write(f"{mode}\t{inp.encode('utf-8').hex()}\t{hashlib.sha256(raw).hexdigest()}\n")
            if dump:
                with open(os.path.join(dump, f"{i:05}.txt"), "wb") as d:
                    d.write(raw)
    print(len(items), "inputs")


if __name__ == "__main__":
    main()
