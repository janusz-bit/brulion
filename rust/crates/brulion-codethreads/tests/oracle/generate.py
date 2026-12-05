#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: inputs of the codethreads module and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header), run with TZ=UTC.
Each line of the fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer
(the format `oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also
written there (`NNNNN.txt`).

The corpus (seeded): thread pages with frontmatter of every key in any letter case, quoted, CRLF,
malformed times, keys after the frontmatter; the edits on them; sections of every mix of states;
snooze presets and phrases in Polish and English at many moments (none in the last days of
year 9999, where the C++ snoozes into year 10000 and the Rust has no such time; and no day count
beyond Julian day 2^31, where Qt's QDate wraps to a year far in the past: the crate's docs); the settling and cleanup rules
over generated times, day counts and settings; times in every spelling Qt reads or refuses.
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

TIMES = ["2026-11-28 10:15", "2026-11-28T18:00:00", "2026-11-28T18:00", "2026-12-01", "\"2026-11-28 10:15\"",
         "'2026-11-28 10:15'", "\"2026-11-28 10:15'", "wczoraj", "2026-13-40 25:00", "2026-02-29 10:00",
         "2024-02-29 10:00", "+2026-11-28 10:15", "-2026-11-28 10:15", "0000-01-01 00:00", "0001-01-01 00:00",
         "9999-12-31 23:59", "2026-11-28 9:15", "2026-11-28 24:00", "2026-11-28 10:15:30", "2026-11-28T10:15:60",
         "  2026-11-28 10:15  ", "", "2026-11-28  10:15", "2026-11-28 10:15 ", "02026-11-28", "2026-1-28",
         "2026-11-28T", "2026-11-28 ", "２０２６-11-28", "2026-03-29 02:30", "\"\"", "'", "\"2026-11-28\""]
KEYS = ["settled", "snoozed", "auto-settle", "Settled", "SNOOZED", "Auto-Settle", "ſettled", "settled ", "project",
        "branch", "settledx"]


def page():
    lines = []
    for _ in range(rng.randint(0, 5)):
        key = rng.choice(KEYS)
        value = rng.choice(TIMES + ["never", "Never", "NEVER", "yes", "never # c", "[never]", "sklep"])
        lines.append(f"{key}: {value}")
    body = rng.choice(["- 🧑 Dodaj rabat 10% — żółw\n", "- 🧑 settled: 2026-11-28 10:00\n", "",
                       "settled: 2026-11-28 10:15\n", "---\nnie frontmatter\n---\n"])
    if rng.random() < 0.15:
        text = body + "\n".join(lines)
    else:
        text = "---\n" + "\n".join(lines) + ("\n" if lines else "") + "---\n" + body
    if rng.random() < 0.15:
        text = text.replace("\n", "\r\n")
    return text


NOWS = ["2026-11-28 12:00", "2026-11-28 19:30", "2026-11-28 18:00", "2026-11-30 08:00", "2026-11-28T12:00:30",
        "2026-12-31 23:30", "2028-02-28 22:00", "2026-11-29 00:00", "2026-11-27 17:59"]
PRESETS = ["1h", "3h", "evening", "tomorrow", "monday", "jutro o 18", "za 2 godziny", "in 30 minutes", "1 grudnia",
           "2026-12-03 07:45", "wczoraj o 9", "2026-11-28 12:00", "dziś", "kiedyś tam", "", " 1h ", "1H", "Evening",
           "pojutrze", "w poniedziałek o 10", "next friday", "tomorrow at 7pm", "za tydzień", "o 15", "today",
           "2026-11-28", "31 grudnia o 23:59", "in 2 hours", "za 90 minut", "jutro rano", "sobota"]


def corpus():
    items = []
    for _ in range(1200):
        items.append(("state", page()))
    for _ in range(800):
        items.append(("edit", F.join([page(), rng.choice(TIMES[:6] + ["", "2026-11-29 08:00"])])))
    for _ in range(600):
        items.append(("section", F.join([rng.choice(["", "2026-11-28 10:00", "x"]),
                                         rng.choice(["", "2026-11-28 18:00", "2026-11-28 11:59", "2026-11-28 12:00",
                                                     "2026-11-28 12:01"]),
                                         rng.choice("01"), rng.choice("01"), rng.choice("01"),
                                         rng.choice(["2026-11-28 12:00", "2026-11-28 18:00", "2026-11-29 00:00"])])))
    for _ in range(900):
        items.append(("snooze", F.join([rng.choice(PRESETS), rng.choice(NOWS)])))
    lasts = ["", "2026-11-20 11:00", "2026-11-21 12:00", "2026-11-22 12:00", "2026-08-30 12:00", "2026-08-30 12:01",
             "2025-01-01 00:00", "9999-12-01 00:00", "2026-11-28 12:00"]
    for _ in range(1500):
        items.append(("rules", F.join([rng.choice(["", "2026-11-02 10:00", "2026-11-21 12:00", "2026-11-28 11:00",
                                                   "9999-12-31 00:00"]),
                                       rng.choice("01"), rng.choice("01"), rng.choice(lasts),
                                       rng.choice(["2026-11-28 12:00", "2026-11-28 11:59"]),
                                       str(rng.choice([7, 0, 1, 90, 30, -3, 100000, 3000000])),
                                       rng.choice("01"),
                                       rng.choice(["open", "draft", "MERGED", "merged", "closed", "", "zamknięty",
                                                   " Closed "]),
                                       rng.choice(["never", "merged", "7", "30", "1", "0", "-3", "jutro", "", " 7",
                                                   "7 ", "+7", "3000000", "99999999999", "Merged"]),
                                       str(rng.choice([0, 0, 1, -1])), rng.choice("01"), rng.choice("01")])))
    for v in TIMES:
        items.append(("time", v))
    return items


def run(oracle, items):
    data = "".join(f"{mode} {inp.encode('utf-8').hex()}\n" for mode, inp in items).encode()
    env = dict(os.environ, TZ="UTC")
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True, env=env).stdout.decode().splitlines()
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
