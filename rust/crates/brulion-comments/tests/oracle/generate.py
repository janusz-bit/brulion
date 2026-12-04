#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: inputs of the comments module and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header), run with TZ=UTC.
Each line of the fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer
(the format `oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are
also written there (`NNNN.txt`).

The corpus (seeded): comment files made of frontmatter lines (known keys in any letter case and
spacing, quotes on one or both sides, unknown keys, blank and white-space lines, CRLF), notes inside
and outside the notebook, times in every ISO form, Polish text, and garbage; each file also
mutated; serialisations with a previous file's unknown keys; ids of authors in many scripts;
threads with answers to answers, to missing comments and to later ones, equal times, duplicate ids.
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
R = "\x1e"

WORDS = ["Czy", "**parter**", "zostaje?", "Zażółć", "gęślą", "jaźń", "ŁÓDŹ", "🦕", "á", "ſ", "K", "x",
         "[[Dom]]", "#tag", "^k3f9", "—", ":", ": ", " #", "#", "\"", "'", "\\", "-", "?", " ", "　", "\t"]

NOTES = ["Projekty/Dom.md", "Plan.md", "Dziennik/2026-11-29.md", "../a.md", "/abs.md", "a\\b.md", "./a.md",
         "a/./b.md", "a/../b.md", "a//b.md", "", " ", "Żółw.md", "Zażółć.md", "a/b/",
         "\"Plan.md\"", "'Plan.md'", "\"Plan.md", "Projekty/Dom nad jeziorem.md", "..", ".", "a/..", "🦕/x.md"]

TIMES = ["2026-11-29T10:12:00", "2026-11-29T10:12", "2026-11-29", "2026-11-29 10:12:05", "2026-11-29T10:12:05Z",
         "2026-11-29T10:12:05+01:00", "2026-11-29T10:12:05-05:30", "2026-11-29T10:12:05.9995", "2026-11-29T24:00",
         "2026-11-29T25:00", "2026-02-30T10:00", "wczoraj", "", "2026—11—29T10:00", "2026-11-29T10:12:05+16:01",
         "2026-11-29T23:59:59.9999+02:00", "0001-01-01T00:00", "9999-12-31T23:59:59", "2026-11-29t10", "2026-11-29T10.5"]

KEYS = ["note", "Note", "NOTE", "block", "Block", "author", "AUTHOR", "created", "Created", "reply-to", "Reply-To",
        "resolved", "Resolved", "kolor", "tags", "x-y", "", " note", "note ", "notatka", "ʀesolved", "rEsOlVeD"]

RESOLVED = ["true", "TRUE", "yes", "Yes", "tak", "TAK", "Tak", "no", "false", "może", "1", "", "\"tak\"", "'yes'", " true "]


def words(n=None):
    return " ".join(rng.choice(WORDS) for _ in range(rng.randint(0, 4) if n is None else n))


def value_for(key):
    k = key.strip().lower()
    if k == "note":
        v = rng.choice(NOTES)
    elif k == "created":
        v = rng.choice(TIMES)
    elif k == "resolved":
        v = rng.choice(RESOLVED)
    elif k == "block":
        v = rng.choice(["k3f9ab", "^abc", "^", "", "żółw", "^^x"])
    elif k == "reply-to":
        v = rng.choice(["20261129-100500-jan-p2x1", "", "a", "żółw"])
    else:
        v = words()
    quote = rng.random()
    if quote < 0.15:
        v = '"' + v + '"'
    elif quote < 0.22:
        v = "'" + v + "'"
    elif quote < 0.27:
        v = '"' + v
    return v


def frontmatter_line():
    r = rng.random()
    if r < 0.06:
        return ""
    if r < 0.1:
        return rng.choice(["   ", "\t", "no colon here", ":value", "- item", "  - 2", "# comment"])
    key = rng.choice(KEYS)
    sep = rng.choice([": ", ":", " : ", ":  ", ":\t"])
    return rng.choice(["", " ", "  "]) + key + sep + value_for(key) + rng.choice(["", "", " ", "\r"])


def comment_file(clean=False):
    lines = [frontmatter_line() for _ in range(rng.randint(0, 8))]
    if clean:
        lines = [l for l in lines if not l.strip().lower().startswith("note")]
    good = "note: " + rng.choice(NOTES[:3] + NOTES[12:15] + NOTES[18:19])
    r = 0 if clean else rng.random()
    if r < 0.6:
        lines.append(good)
    elif r < 0.85:
        lines.insert(rng.randint(0, len(lines)), good)
    opening = rng.choice(["---\n", "---\r\n"]) if clean else rng.choice(["---\n"] * 6 + ["---\r\n"] * 2 + ["--- \n", " ---\n", "----\n", "﻿---\n", ""])
    closing = "---" if clean else rng.choice(["---"] * 6 + [" --- ", "---\r", "----", "--", "\t---"])
    body = "\n".join(words() for _ in range(rng.randint(0, 4)))
    nl = rng.choice(["\n", "\n", "\r\n"])
    end = rng.choice(["\n", "", "\r\n"])
    text = opening + nl.join(lines) + (nl if lines else "") + closing + end + body
    if not clean and rng.random() < 0.05:
        text = text[:rng.randint(0, len(text))]
    return text


def mutate(text):
    chars = list(text)
    for _ in range(rng.randint(1, 3)):
        i = rng.randrange(len(chars) + 1)
        op = rng.randrange(3)
        if op == 0 and chars:
            del chars[min(i, len(chars) - 1)]
        elif op == 1:
            chars.insert(i, rng.choice(["\n", "-", ":", "\"", " ", "ż", "\r", "#", "^"]))
        elif chars:
            chars[min(i, len(chars) - 1)] = rng.choice(["\n", "-", ":", "a", "'"])
    return "".join(chars)


IDS = ["20261129-101200-ania-k3f9", "a", "id", "żółw", "x y", "🦕", ""]
AUTHORS = ["Ania Żółwińska", "", "  ", "Jan", "x" * 60, "-Jan-", "Ana María", "Łukasz Ślęzak-Óbryk", "ĲSSEL",
           "İstanbul", "Σίσυφος", "Ферма", "李", "🦕 Dino", "a" * 31 + "--b", "---", "Zoë 2", "ß", "ﬁ", "Ⅻ", "áb",
           "_under_score_", "O'Neil", "x" * 31 + "żb", "Æsir", "Øre", "Đorđe"]


def corpus():
    items = []
    for _ in range(3000):
        text = comment_file()
        items.append(("parse", rng.choice(IDS[:-1]) + F + text))
        if rng.random() < 0.5:
            items.append(("parse", rng.choice(IDS[:-1]) + F + mutate(text)))
    for _ in range(2500):
        text = comment_file(clean=True)
        items.append(("parse", rng.choice(IDS[:-1]) + F + text))
    for _ in range(2000):
        note = rng.choice(NOTES + ["Plan.md"] * 5)
        fields = [note, rng.choice(["", "k3f9ab", "^abc", "a b"]), rng.choice(AUTHORS + [words(2), ": x", "#a", " a", "a "]),
                  rng.choice(TIMES), rng.choice(["", "a", "20261129-100500-jan-p2x1", "\"q\""]), rng.choice(["0", "1"]),
                  rng.choice(["", "x", "x\n", "Czy **parter** zostaje?\nDruga linia.\n", words(), "\n", "a\r\n"]),
                  rng.choice(["", comment_file(), comment_file(), "---\nkolor: zielony\nnote: a.md\n\n  \n---\n"])]
        items.append(("ser", F.join(fields)))
    for _ in range(1500):
        when = "%04d-%02d-%02d %02d:%02d:%02d" % (rng.randint(1, 9999), rng.randint(1, 12), rng.randint(1, 28),
                                                  rng.randint(0, 23), rng.randint(0, 59), rng.randint(0, 59))
        author = rng.choice(AUTHORS + [words(rng.randint(1, 5))])
        random_ = rng.choice([0, 1, 25, 26, 456975, 456976, 4294967295, rng.randrange(2 ** 32)])
        items.append(("id", F.join([when, author, str(random_)])))
    for _ in range(1500):
        n = rng.randint(1, 8)
        ids = [rng.choice("abcdefgh") for _ in range(n)]
        recs = []
        for i in range(n):
            created = rng.choice(["2026-11-29T10:0%d" % rng.randint(0, 9), "2026-11-29T10:0%dZ" % rng.randint(0, 9),
                                  "2026-11-29T11:0%d+01:00" % rng.randint(0, 9), "", "zły", "2026-11-29"])
            reply = rng.choice(["", "", rng.choice(ids), "zgubiony"])
            recs.append(F.join([ids[i], created, reply]))
        items.append(("threads", R.join(recs)))
    return items


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    items = corpus()
    data = "".join(f"{mode} {inp.encode().hex()}\n" for mode, inp in items).encode()
    env = dict(os.environ, TZ="UTC")
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True, env=env).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    if dump:
        os.makedirs(dump, exist_ok=True)
    rows = []
    for i, ((mode, inp), answer) in enumerate(zip(items, lines)):
        raw = bytes.fromhex(answer)
        rows.append(f"{mode}\t{inp.encode().hex()}\t{hashlib.sha256(raw).hexdigest()}\n")
        if dump:
            with open(os.path.join(dump, f"{i:04}.txt"), "wb") as d:
                d.write(raw)
    with open(OUT, "wb") as f:
        f.write(gzip.compress("".join(rows).encode("ascii"), compresslevel=9, mtime=0))
    print(len(items), "inputs")


if __name__ == "__main__":
    main()
