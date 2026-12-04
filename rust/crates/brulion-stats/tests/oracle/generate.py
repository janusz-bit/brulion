#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: texts and what the C++ stats module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNNN.txt`).

The corpus (seeded): pages and selections made of every block the counter knows — frontmatter
(closed, unclosed, after a BOM), page and block properties, headings, setext underlines, lists,
tasks with tokens, quotes, callouts, rules, tables, fences (backticks, tildes, in lists and
quotes, unclosed), display formulas, comments over lines, HTML, links, embeds, references,
footnotes, escapes — with Polish prose, numbers with grouping spaces, emoji sequences, combining
marks, control characters, CRLF; and plain texts of the same characters. Qt 6.12's grapheme finder
cuts characters next to Devanagari and flags after emoji (the crate's docs): the corpus has none.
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

WORDS = ["Ala", "ma", "kota.", "Zażółć", "gęślą", "jaźń", "biało-czerwony", "m.in.", "np.", "3,14", "10:30",
         "2026-10-14", "100%", "1/2", "—", "–", "-", "…", "„Pan", "Tadeusz”", "👍", "🙂", "super👍", "👍🏽",
         "👨‍👩‍👧", "https://example.com/a-b?c=d#e", "jan.kowalski@example.pl", "w las",
         "1 000 000", "12 345,67", "5 kg", "jeden​dwa", "ząb", "\U0001D400\U0001D401",
         "Привет", "αβγ", "don't", "rock'n'roll", "a\u0000b\u0007", "**gruby**", "*pochyły*", "~~skreślony~~",
         "==zakreślony==", "`kod`", "[[Strona]]", "[[Folder/Inna|etykieta]]", "[[Strona#Nagłówek]]",
         "[ten artykuł](https://example.com/x)", "<https://example.com>", "<mailto:jan@example.pl>",
         "![[Rysunek.svg]]", "![zdjęcie](assets/kot.png)", "((abc123))", "[^1]", "%%ukryte%%", "<!-- html -->",
         "<b>pogrubiony</b>", "<span style=\"x\">", "a < b", "2 > 1", "\\*nie\\*", "2\\*3", "📅 2026-10-15",
         "⏰ 2026-10-15 09:00", "🔁 every week", "✅ 2026-10-14", "[#A]", "^abc123", "#tag", "#[[Wiele słów]]",
         "%%", "<!--", "-->", "$$", "$x$", "`", "|", "\\|", "ŁÓDŹ", "á", " ", " ", " ", "\t",
         "x²", "٣", "Ⅻ", "ǅ", "\U0001D7CE", "1 \U0001D7CE"]
LINES = ["---", "tags: [praca, dom]", "tytuł: Zażółć", "...", "tags:: praca", "alias:: Zadania", "  id:: 650c1b2a",
         "priorytet:: wysoki", "# Jeden", "## Dwa trzy", "###### Sześć", "####### Siedem", "#tag zostaje", "=====",
         "-", "- ", "* dwa", "+ trzy", "1. cztery", "12) pięć", "-5 stopni", "1234567890. nie lista",
         "- [ ] Kupić mleko 📅 2026-10-15", "- [x] Zrobione ✅ 2026-10-14", "- TODO Zadzwonić [#A]",
         "- DONE gotowe", "  SCHEDULED: <2026-10-15 Thu>", "> Cytat jeden", "> > zagnieżdżony", "> [!note] Tytuł",
         "> treść", "***", "_ _ _", "- - -", "| Imię | Wiek |", "|---|:---:|", "| Zażółć | 12 |", "| a \\| b | |",
         "```js", "```", "~~~~", "```a`b```", "```query", "  ```calc", "> ```", "$$", "$$a+b$$", "$$$", "%%",
         "<!-- jeden", "dwa -->", "[^1]: Przypis.", "^kod1", "", "   ", "\t", "﻿---"]


def text_line():
    return rng.choice(["", "", "- ", "> ", "  ", "# "]) + " ".join(rng.choice(WORDS) for _ in range(rng.randint(0, 7)))


def page():
    out = []
    for _ in range(rng.randint(0, 14)):
        out.append(rng.choice(LINES) if rng.random() < 0.45 else text_line())
    text = "\n".join(out)
    if rng.random() < 0.15:
        text = text.replace("\n", "\r\n")
    if rng.random() < 0.05:
        text = "﻿" + text
    return text


def corpus():
    items = []
    for _ in range(3000):
        items.append(("md", F.join([page(), rng.choice(["1", "1", "0"])])))
    for _ in range(1200):
        items.append(("plain", " ".join(rng.choice(WORDS + ["\n", "\r\n", "\r", "  "]) for _ in range(rng.randint(0, 10)))))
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
