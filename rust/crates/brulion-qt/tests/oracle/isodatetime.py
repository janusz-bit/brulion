#!/usr/bin/env python3
"""Writes tests/qt_isodatetime.txt: texts and what Qt 6.12's QDateTime::fromString(text, Qt::ISODate)
and QDate::fromString(text, Qt::ISODate) made of them.

    python3 -I tests/oracle/isodatetime.py <path to the built rust/tools/qt-oracle binary>

Each line: the text as hex, a tab, the oracle's answer (mode `isodatetime`, run with TZ=UTC).
The corpus is fixed (seeded): hand-written edge cases (24:00, fractions of hours, minutes and
seconds, rounding into the next second, offsets in every form and beyond ±16 h, separators that
are punctuation in other scripts, Polish text, astral characters) and texts generated from parts.
"""
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_isodatetime.txt")

EDGES = [
    "", "2026-11-29", "2026-11-29T10:12:00", "2026-11-29T10:12", "2026-11-29T10", "2026-11-29 10:12:05",
    "2026-11-29t10:12:05", "2026-11-29T10:12:05Z", "2026-11-29T10:12:05z", "2026-11-29T10:12:05+01:00",
    "2026-11-29T10:12:05-05:30", "2026-11-29T10:12:05+0130", "2026-11-29T10:12:05+01", "2026-11-29T10:12:05+1",
    "2026-11-29T10:12:05+00:00", "2026-11-29T10:12:05-00:00", "2026-11-29T10:12:05+23:59", "2026-11-29T10:12:05+16:00",
    "2026-11-29T10:12:05+16:01", "2026-11-29T10:12:05-16:00", "2026-11-29T10:12:05-17", "2026-11-29T10:12:05+24:00",
    "2026-11-29T10:12:05+01:60", "2026-11-29T10:12:05+-1", "2026-11-29T10:12:05+ 1", "2026-11-29T10:12:05+1:5",
    "2026-11-29T10:12:05+:30", "2026-11-29T10:12:05+01:", "2026-11-29T10:12:05.5", "2026-11-29T10:12:05,5",
    "2026-11-29T10:12:05.123", "2026-11-29T10:12:05.1234", "2026-11-29T10:12:05.9995", "2026-11-29T10:12:59.9999",
    "2026-11-29T23:59:59.9999", "2026-12-31T23:59:59.9999", "9999-12-31T23:59:59.9999", "2026-11-29T10.5",
    "2026-11-29T10:30.5", "2026-11-29T10,25", "2026-11-29T24:00", "2026-11-29T24:00:00", "2026-11-29T24:00:00.000",
    "2026-11-29T24:00:01", "2026-11-29T24", "2026-11-29T25:00", "2026-12-31T24:00", "9999-12-31T24:00",
    "2026-11-29T10:60", "2026-11-29T10:12:60", "2026-11-29T1", "2026-11-29T", "2026-11-29X10:00",
    "2026-11-29T10:1", "2026-11-29T10:123", "2026-11-29T10:12:5", "2026-11-29T10:12:055", "2026-11-29T10:12:05.",
    "2026-11-29T10:12:05.1.2", "2026-11-29T10:12:05,1,2", "2026-11-29T10:12:05.1,2", "2026-11-29T10:12:05,1.2",
    "2026-11-29T10:12:05.x", "2026-11-29T10:12:05.-1", "2026-02-29", "2024-02-29", "2026-02-30", "2026-13-01",
    "2026-00-10", "2026-11-00", "0000-01-01", "0001-01-01", "9999-12-31", "10000-01-01", "2026/11/29", "2026.11.29",
    "2026_11_29", "2026—11—29", "2026—11—29T10:00", "2026+11+29", "2026 11 29", "2026-1-29", "2026-11-2",
    "2026-11-29 ", "2026-11-290", "2026-11-29Z", "2026-11-29T10:12:05ZZ", " 2026-11-29", "+026-11-29",
    "2026-11-29T10:12:05 ", "2026-11-29T 10:12", "2026-11-29T10:12:05+01:00Z", "2026-11-29T10:12:05Z+01",
    "2026-11-29T-10:12", "2026-11-29T10-12", "2026-11-29T10:12:05.0000000000000000000001",
    "2026-11-29T10:12:05.99999999999999999999", "2026-11-29T10:12:05.18446744073709551616", "2026-11-29T٠١:00",
    "2026-11-29T10:12:05+٠١", "٢٠٢٦-11-29", "2026-11-29T10:12:05+01:00\n", "2026-11-29\n", "2026-11-29T10:12:05\x00",
    "2026-11-29T10:12:05+01 ", "żółw", "2026-11-29T10:12:05😀", "😀26-11-29", "2026😀11-29", "2026-11-29T10:12:05+😀",
    "2026-11-29T23:59:59,9996", "2026-11-29T23:59.99999", "2026-11-29T23.9999999", "2026-11-29T00:00:00.0005",
    "2026-11-29T00:00:00.0004999", "2026-11-29T10:12:05.000", "2026-11-29T10:12:05.0005", "2026-11-29T10:12:05.00049",
    "2026-11-29T10:12:05+é1", "2026-11-29T10:12:05+0é", "2026-11-29T10:12:05+ 1",
]

PARTS_DATE = ["2026-11-29", "2024-02-29", "2026-02-29", "0001-01-01", "9999-12-31", "2026—11—29", "2026/11/29",
              "1999-12-31", "2026-13-01", "2026-04-31", "20261129", "2026-11-2x"]
PARTS_SEP = ["T", "t", " ", "", "X", "TT", "\t"]
PARTS_TIME = ["10", "10:12", "10:12:05", "24", "24:00", "24:00:00", "23:59:59", "00:00", "7:05", "10:12:5", "99",
              "10:60", "10:12:61", "1012", "10:1205"]
PARTS_FRAC = ["", "", "", ".5", ",5", ".999", ".9995", ".00049", ".123456", ".", ",", ".9", ".99999999", ".1.2", ".x"]
PARTS_ZONE = ["", "", "Z", "z", "+01:00", "-05:30", "+0130", "+01", "-1", "+00:00", "+16:00", "-16:01", "+23:59",
              "+1:5", "+-1", "+ 1", "+01:", "Z ", "+01:00:00"]


def generated(r):
    out = []
    for _ in range(4000):
        out.append(r.choice(PARTS_DATE) + r.choice(PARTS_SEP) + r.choice(PARTS_TIME) + r.choice(PARTS_FRAC)
                   + r.choice(PARTS_ZONE))
    for _ in range(600):
        y, m, d = r.randint(0, 10000), r.randint(0, 13), r.randint(0, 32)
        h, mi, s = r.randint(0, 25), r.randint(0, 61), r.randint(0, 61)
        frac = "." + "".join(r.choice("0123456789") for _ in range(r.randint(1, 7))) if r.random() < 0.4 else ""
        out.append(f"{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}{frac}{r.choice(PARTS_ZONE)}")
    alphabet = "0123456789-:T.Z+ ,tz—ż"
    for _ in range(400):
        base = list(r.choice(EDGES[1:20]))
        for _ in range(r.randint(1, 3)):
            i = r.randrange(len(base) + 1)
            op = r.randrange(3)
            if op == 0 and base:
                base[min(i, len(base) - 1)] = r.choice(alphabet)
            elif op == 1:
                base.insert(i, r.choice(alphabet))
            elif base:
                del base[min(i, len(base) - 1)]
        out.append("".join(base))
    return out


def main():
    oracle = sys.argv[1]
    r = random.Random(20261204)
    texts = EDGES + generated(r)
    data = "".join(f"isodatetime {t.encode().hex()}\n" for t in texts).encode()
    env = dict(os.environ, TZ="UTC")
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True, env=env).stdout.decode().splitlines()
    assert len(lines) == len(texts), (len(lines), len(texts))
    with open(OUT, "w", encoding="ascii") as f:
        for t, answer in zip(texts, lines):
            f.write(f"{t.encode().hex()}\t{answer}\n")
    print(len(texts), "texts")


if __name__ == "__main__":
    main()
