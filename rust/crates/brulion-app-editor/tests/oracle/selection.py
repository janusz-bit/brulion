#!/usr/bin/env python3
"""Generates scripts for the selection's differential test and records the C++ answers.

    python3 -I selection.py <selection-oracle binary> <count> <out.txt.gz> [seed]

Each script is a page of editor.py's kind and 4–24 operations: the selection's and the
clipboard's (tests/oracle/selection.cpp's header) mixed with some of editor.py's. Every output line
is "<script hex>\t<answer hex>"; tests/selection_oracle.rs replays them and compares every step.
"""

import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import editor  # noqa: E402

PASTES = [
    "zwykły tekst ąę", "- nowy ż\n\t- dziecko 🎉", "```\nkod ąę\n```", "```js\nlet a = 1;",
    "Akapit pierwszy\n\nAkapit drugi 😀", "- [ ] zadanie ^xyz1", "- [x] mleko ✅ 2026-10-15", "> cytat",
    "- a\r\n- b\r\n", "1. pierwszy\n2. drugi", "2025. rok", "---\ntytuł: x\n---\n- po", "status:: done",
    "https://example.com/kot.jpg", "  https://example.com/łąka.png \n", "| a | b |\n| - | - |\n| 1 | 2 |",
    "- Blok z innej strony #inne ^inny1", "- jeden ^blk1\n- dwa", "", "\n\n", "* dwa", "x\n  ciąg",
]


def paste(rng):
    if rng.random() < 0.25:
        return editor.text(rng, 3)
    return rng.choice(PASTES)


def op(rng):
    r = lambda: rng.randint(-1, 9) if rng.random() < 0.1 else rng.randint(0, 7)
    k = lambda: rng.randint(-1, 25) if rng.random() < 0.15 else rng.randint(0, 12)
    g = lambda: rng.randint(0, 9)
    selection = [
        lambda: ["r", r(), r()], lambda: ["r", r(), r()], lambda: ["C"],
        lambda: ["p", r()], lambda: ["p", r()], lambda: ["E", r()],
        lambda: ["y", rng.choice([1, -1])], lambda: ["A"],
        lambda: ["K", rng.randint(0, 1)], lambda: ["Q"], lambda: ["Y"],
        lambda: ["Ti"], lambda: ["To"], lambda: ["Su"], lambda: ["Sd"],
        lambda: ["Sm", g(), rng.randint(0, 3)], lambda: ["Sb", g(), rng.randint(0, 2), paste(rng)],
        lambda: ["St", rng.choice(["todo", "doing", "done", ""])], lambda: ["Sc"],
        lambda: ["R", paste(rng)], lambda: ["Vo", paste(rng)],
        lambda: ["P", r(), k(), k(), paste(rng)], lambda: ["P", r(), k(), k(), paste(rng)],
        lambda: ["Pe", r(), k(), k(), paste(rng)],
        lambda: ["V", r(), k(), k(), paste(rng)],
        lambda: ["V", r(), k(), k(), ""],
        lambda: ["Ke", r(), k(), k(), rng.randint(0, 1)],
        lambda: ["e", r(), k()],
        lambda: ["u"], lambda: ["u"], lambda: ["U"],
        lambda: ["f", r()], lambda: ["z", r()], lambda: ["Z"],
    ]
    if rng.random() < 0.75:
        return rng.choice(selection)()
    return editor.op(rng)


def script(rng):
    # (No inline calculations: what the calculator cannot answer the C++ fake host's Dataview
    # does, and the Rust fake host has none — a paste into `= 2 + 2` makes such expressions.)
    while True:
        ops = [editor.page(rng)]
        for _ in range(rng.randint(4, 24)):
            ops.append("\x1f".join(str(x) for x in op(rng)))
        s = "\x1e".join(ops)
        if "`=" not in s:
            return s


def main():
    editor.script = script
    editor.main()


if __name__ == "__main__":
    main()
