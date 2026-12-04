#!/usr/bin/env python3
"""Writes tests/qt_history_localstore.txt: sequences of LocalStore and History operations and the
SHA-256 of what the C++ module made of them (its files' bytes, its answers) after every step.

    python3 -I tests/oracle/history_localstore.py <the built oracle> [<dump folder>]

The oracle is `history_localstore.cpp` here linked with the C++ module (see its header). Each
line of the fixture: the case as hex (operations joined by U+001E, fields by U+001F), a tab, the
SHA-256 of the dump (the format `history_localstore.cpp` and `tests/history_localstore_oracle.rs`
share). With a dump folder the dumps are also written there (`NNNN.txt`).

The corpus (seeded): two stores on one file with sets (Polish keys, keys around U+FFFF, values
of every JSON kind and Qt's number edge cases), removals, clears, flushes, reloads, another
program's writes (valid, duplicate keys, a byte order mark, arrays, garbage); two History
instances on one folder with snapshots at given times and by the clock (dedupe, throttle, the
always-kept reasons, clocks set back), renames, removals, prunes and policies.
"""
import hashlib
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_history_localstore.txt")
rng = random.Random(20261204)
F = "\x1f"
R = "\x1e"

KEYS = ["a", "ui/folds/Łódź.md", "sync/base/x.md", "trash/.trash/ż.md", "😀", "\ue000", "a\uffff", "a\uffff1",
        "zażółć", "", "sync/", "Sync/X"]
VALUES = ["1", "1.0", "-0", "0.1", "1e20", "9007199254740993", "-12345678901234567890", "true", "false", "null",
          "\"gęś\"", "\"\"", "\"a\\u0000b\"", "[1,\"ą\",null]", "[]", "{}", "{\"etag\":\"3\",\"size\":2}",
          "{\"b\":1,\"a\":{\"c\":[1.5]}}", "\"\\ud83d\\ude00\"", "2.5e-7", "123456789012", "\"\\t\\n\""]
WRITES = ["{}", "{\"a\":1}", "{\"a\":1,\"a\":2}", "\ufeff{\"ż\":\"ź\"}", "[1]", "{ to nie jest JSON", "",
          " {\"sync/base/x.md\" : {\"n\": 3} } ", "{\"zażółć\":null,\"😀\":true}", "{\"a\":1}x", "null",
          "{\"\\u0105\":1}"]

PATHS = ["a.md", "Dziennik/środa.md", "żółw.md", "Zadania/ąę.txt"]
PATH_SPELLINGS = PATHS + ["./a.md", "Dziennik//środa.md", "z\u0307o\u0301\u0142w.md", "", "/a.md"]
TEXTS = ["", "x", "zażółć gęślą jaźń", "- [ ] zadanie\r\n", "\ufeffz BOM-em", "same", "wersja 2"]
REASONS = ["user", "system", "sync", "import", "external", "replace", "restore"]
BASE = 1_791_964_800_000  # 2026-10-14 08:00 UTC


def store_op():
    i = str(rng.randint(0, 1))
    r = rng.random()
    if r < 0.35:
        return ["S", i, rng.choice(KEYS), rng.choice(VALUES)]
    if r < 0.45:
        return ["R", i, rng.choice(KEYS)]
    if r < 0.48:
        return ["C", i]
    if r < 0.72:
        return ["F", i]
    if r < 0.80:
        return ["L", i]
    if r < 0.93:
        return ["W", rng.choice(WRITES)]
    return ["G", str(rng.randint(0, 40))]


class Clock:
    def __init__(self):
        self.t = BASE

    def next(self):
        self.t += rng.choice([1000, 60_000, 299_999, 300_000, 300_001, 6 * 60_000, -86_400_000, 31 * 86_400_000, 0])
        return self.t


def history_op(clock):
    i = str(rng.randint(0, 1))
    r = rng.random()
    if r < 0.30:
        return ["H", i, rng.choice(PATH_SPELLINGS), rng.choice(TEXTS), rng.choice(REASONS), str(clock.next())]
    if r < 0.60:
        return ["T", i, rng.choice(PATH_SPELLINGS), rng.choice(TEXTS), rng.choice(REASONS), str(clock.next())]
    if r < 0.70:
        return ["N", i, rng.choice(PATH_SPELLINGS), rng.choice(PATH_SPELLINGS)]
    if r < 0.77:
        return ["D", i, rng.choice(PATH_SPELLINGS)]
    if r < 0.87:
        return ["P", i, str(rng.randint(0, 7)), str(rng.randint(0, 40)), str(rng.randint(0, 3)), str(clock.next())]
    return ["Y", i, str(rng.choice([0, 300, 5]))]


def cases():
    out = []
    for _ in range(600):
        out.append([store_op() for _ in range(rng.randint(1, 40))])
    for _ in range(600):
        clock = Clock()
        out.append([history_op(clock) for _ in range(rng.randint(1, 30))])
    for _ in range(200):
        clock = Clock()
        out.append([rng.choice([store_op, lambda: history_op(clock)])() for _ in range(rng.randint(1, 30))])
    return out


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    all_cases = cases()
    lines = [R.join(F.join(op) for op in case).encode("utf-8").hex() for case in all_cases]
    run = subprocess.run([oracle], input="\n".join(lines) + "\n", capture_output=True, text=True, check=True,
                         env={**os.environ, "TZ": "UTC"})
    answers = run.stdout.splitlines()
    assert len(answers) == len(lines), (len(answers), len(lines))
    if dump:
        os.makedirs(dump, exist_ok=True)
    with open(OUT, "w", encoding="utf-8") as f:
        for n, (line, answer) in enumerate(zip(lines, answers)):
            text = bytes.fromhex(answer)
            f.write(f"{line}\t{hashlib.sha256(text).hexdigest()}\n")
            if dump:
                with open(os.path.join(dump, f"{n:04}.txt"), "wb") as d:
                    d.write(text)
    print(f"{len(lines)} cases written to {OUT}")


if __name__ == "__main__":
    main()
