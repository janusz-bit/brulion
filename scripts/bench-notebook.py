#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Writes a notebook for start-up measurements (docs/PERFORMANCE.md "Cold start").

    scripts/bench-notebook.py <folder> [--notes 3000] [--blocks 20]

Every note has a heading and `--blocks` outline blocks with links to other notes, tags, tasks and
Polish text; one note in thirty is a journal day. The same arguments always write the same files
(no randomness, no dates of today), so two measurements read the same notebook. Existing files
of the same names are overwritten, nothing else in the folder is touched.
"""

import argparse
import datetime
import pathlib
import sys

WORDS = (
    "zażółć gęślą jaźń kaczeńce źdźbło trawy łąka ścieżka wędrówka księżyc notatka projekt "
    "spotkanie zadanie pomysł żółw chrząszcz świerszcz pszczoła miód jabłko gruszka śliwka "
    "rozdział akapit przypis odnośnik szkic wersja poprawka termin budżet umowa faktura"
).split()
TAGS = ("projekt", "pilne", "dom", "praca", "pomysł", "zdrowie", "książki", "podróże")


def words(seed: int, count: int) -> str:
    return " ".join(WORDS[(seed * 7 + i * 13) % len(WORDS)] for i in range(count))


def note_name(i: int) -> str:
    return f"Notatka {i:04d} {WORDS[i % len(WORDS)]}"


def note_text(i: int, notes: int, blocks: int) -> str:
    lines = [f"# {note_name(i)}", ""]
    for b in range(blocks):
        seed = i * 31 + b
        text = words(seed, 9 + seed % 7)
        if b % 5 == 0:
            text += f" [[{note_name((i * 17 + b * 101 + 1) % notes)}]]"
        if b % 4 == 1:
            text += f" #{TAGS[seed % len(TAGS)]}"
        if b % 7 == 2:
            text = f"TODO {text}"
        elif b % 7 == 5:
            text = f"DONE {text}"
        indent = "  " if b % 3 == 2 else ""
        lines.append(f"{indent}- {text}")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("folder", type=pathlib.Path)
    parser.add_argument("--notes", type=int, default=3000)
    parser.add_argument("--blocks", type=int, default=20)
    args = parser.parse_args()
    if args.notes < 1 or args.blocks < 1:
        parser.error("--notes and --blocks are at least 1")

    journals = args.folder / "journals"
    journals.mkdir(parents=True, exist_ok=True)
    first_day = datetime.date(2026, 1, 1)
    for i in range(args.notes):
        text = note_text(i, args.notes, args.blocks)
        if i % 30 == 29:
            day = first_day + datetime.timedelta(days=i // 30)
            path = journals / f"{day:%Y-%m-%d}.md"
            text = text.split("\n", 2)[2]  # a journal day has no heading of its own
        else:
            path = args.folder / f"{note_name(i)}.md"
        path.write_text(text, encoding="utf-8", newline="\n")
    print(f"{args.notes} notes of {args.blocks} blocks in {args.folder}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
