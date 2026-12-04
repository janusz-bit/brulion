#!/usr/bin/env python3
"""Scenarios for the Vault's differential test (vault_scenarios.cpp, ../vault_scenarios_oracle.rs).

Writes one scenario per line (the hex of its operations' UTF-8, operations joined by U+001E, fields
by U+001F) to stdout; run them through the C++ oracle and keep "<scenario>\t<answer>" lines:

    python3 -I vault_scenarios.py 1500 > /tmp/in.txt
    TZ=UTC ./vault-oracle < /tmp/in.txt > /tmp/out.txt
    paste /tmp/in.txt /tmp/out.txt | gzip -9n > ../qt_vault_scenarios.txt.gz
"""

import random
import sys
import unicodedata

F = "\x1f"
R = "\x1e"
START = 1791972672000  # 2026-10-14 10:11:12 UTC, the vault's clock

NAMES = [
    "Żółw.md", "notatka.md", "Notatka.md", "a.md", "b.md", "Strona.md", "Raport.PDF",
    "Projekty/Dom.md", "Projekty/dom.md", "projekty/Ogród.md", "Projekty/Łąki/Żółw.md",
    "Dziennik/2026-10-14.md", "Dziennik/2026-10-14 środa.md", "assets/zdjęcie.png",
    "assets/a.bin", "Zakupy", "Zakupy/Lista ż.md", "Przepisy/Żurek.md", "Przepisy",
    "Książki/Lalka.md", "Biblioteka/Polska/Lalka.md", "F/x.md", "F/G/y.md", "F",
    ".obsidian/app.json", ".git/HEAD", "~syncthing~a.md.tmp", "Strona.sync-conflict-20261014-101010-ABCDEFG.md",
    ".trash/old.md", ".brulion/comments/20261129-101200-ania-k3f9.md", "logseq/config.edn",
    "Nowa notatka.md", "Nowa notatka 2.md", "szkic.Md", "Szkic.md", "kopia/b.md",
]
FOLDERS = ["Projekty", "projekty", "Dziennik", "F", "F/G", "Zakupy", "Przepisy", "assets", "Książki",
           "Archiwum", "Archiwum/2025", "Odzyskane", "Nowy folder", ".obsidian", ".stversions/Old"]
TEXTS = [
    "", "a", "b", "- żółw\n", "- rano\n- południe\n", "linia 1\r\nlinia 2\r\n", "\ufeff# Tytuł\n",
    "# Zażółć gęślą jaźń\r\n- [ ] zadanie ⏰ 2026-10-15 09:00\r\n", "to samo", "v0", "v1", "v2",
    "Prus", "- masło", "obce", "\tkod\rstary mac\n", "🙂 emoji", "aaaa", "bbbb",
]
SOURCES = ["u", "e", "s", "i", "y"]


def nfd(s):
    return unicodedata.normalize("NFD", s)


def name(rng):
    n = rng.choice(NAMES + FOLDERS)
    if rng.random() < 0.08:
        n = nfd(n)
    if rng.random() < 0.05:
        n = "./" + n
    return n


def trash_name(rng):
    base = rng.choice(["a.md", "Żółw.md", "Projekty/Dom.md", "Zakupy", "F", "Przepisy/Żurek.md", "b.md"])
    stamp = rng.choice(["", " (20261014-101112)", " (20261014-101112) 2", " (20261014-101113)"])
    if stamp and "." in base.rsplit("/", 1)[-1]:
        stem, ext = base.rsplit(".", 1)
        base = f"{stem}{stamp}.{ext}"
    else:
        base += stamp
    return ".trash/" + base


def text(rng):
    return rng.choice(TEXTS)


def scenario(rng):
    ops = []
    mtime = [1700000000000]

    def next_mtime():
        if rng.random() < 0.15:
            return mtime[0]  # the same stat as the previous write behind
        mtime[0] += 1000
        return mtime[0]

    for _ in range(rng.randint(0, 6)):
        ops.append(["w", rng.choice(NAMES), text(rng), str(next_mtime())])
    if rng.random() < 0.2:
        ops.append(["w", trash_name(rng), text(rng), str(next_mtime())])
    ops.append(["o"])
    clock = START
    for _ in range(rng.randint(3, 18)):
        r = rng.random()
        src = rng.choice(SOURCES)
        if r < 0.10:
            ops.append(["w", name(rng), text(rng), str(next_mtime())])
        elif r < 0.13:
            ops.append(["x", name(rng)])
        elif r < 0.16:
            ops.append(["m", name(rng), name(rng)])
        elif r < 0.18:
            ops.append(["d", rng.choice(FOLDERS)])
        elif r < 0.22:
            clock += rng.choice([1000, 2000, 10 * 60 * 1000])
            ops.append(["k", str(clock)])
        elif r < 0.34:
            ops.append(["T", name(rng), text(rng), src])
        elif r < 0.38:
            ops.append(["B", name(rng), text(rng), src])
        elif r < 0.46:
            ops.append(["U", name(rng), text(rng), text(rng), src])
        elif r < 0.52:
            ops.append(["C", name(rng), text(rng), src])
        elif r < 0.55:
            ops.append(["F", rng.choice(FOLDERS + NAMES)])
        elif r < 0.63:
            ops.append(["N", name(rng), name(rng), src])
        elif r < 0.70:
            ops.append(["R", name(rng), src])
        elif r < 0.72:
            ops.append(["P", name(rng), src])
        elif r < 0.77:
            ops.append(["S", trash_name(rng), src])
        elif r < 0.78:
            ops.append(["E"])
        elif r < 0.84:
            ops.append(["Z"])
        elif r < 0.90:
            ops.append(["r", name(rng)])
        elif r < 0.94:
            ops.append(["q", name(rng)])
        elif r < 0.96:
            ops.append(["e", name(rng).lower() if rng.random() < 0.5 else name(rng).upper()])
        elif r < 0.98:
            ops.append(["i", trash_name(rng)])
        elif r < 0.99:
            ops.append(["h", rng.choice(["", "cli", "replace"])])
        else:
            ops.append(["o"])
    return R.join(F.join(op) for op in ops)


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    rng = random.Random(20261204)
    for _ in range(count):
        print(scenario(rng).encode("utf-8").hex())


if __name__ == "__main__":
    main()
