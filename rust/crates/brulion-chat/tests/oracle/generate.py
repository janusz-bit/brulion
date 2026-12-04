#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt: inputs of the chat module and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header), run with TZ=UTC.
Each line of the fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer
(the format `oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are
also written there (`NNNN.txt`).

The corpus (seeded): pages made of frontmatter lines (partner, parent, fork, side, marks, flag
lists in their forms), messages (markers, indentation, tabs, fences, times, pictures,
reminders, wakes), look-alikes and garbage, CRLF; each also mutated; and the edits on them.
"""
import hashlib
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")
rng = random.Random(20261204)
F = "\x1f"

WORDS = ["Zażółć", "gęślą", "jaźń", "Co mam jutro?", "Plan", "żółw", "🦕", "ſ", "\u212a", "a\u0301", "x", "ŁÓDŹ",
         "[[Dom]]", "([[Dom]])", "([[Projekty/Dom|dom]])", "**b**", "`k`", "==y==", "[a](https://e.pl)", "#tag",
         "⏰ 2026-11-16 09:00", "⏰! 2026-11-17", "(@2026-11-18 10:00)", "![[a.jpg]]", "![[b.PNG|300]]",
         "![z](assets/ż.webp \"t\")", "![](https://e.pl/a.jpg)", "![[Notatka]]", "↩", "[[AI/x]]", "…", "—", "?", "!",
         ".", "\u00a0", "\u3000", "\t", "  ", "a/b: c? <d>", "-", "1.", "> q", "|t|", "## H"]

FM = ["zadania: ignoruj", "tasks: ignore", "partner: pirat/rozmowa", "Partner: \"acp:claude\"", "partner:",
      "parent: \"[[AI/2026-11-22 Plan wyjazdu]]\"", "Parent: [[AI/R|tamta]]", "parent: '[[AI/Żółw#K]]'",
      "parent: \"[[]]\"", "fork: \"[[AI/a]]\"", "fork: [[AI/b|c]]", "fork: \"[[]]\"", "side: \"[[AI/x]]\"",
      "SIDE-FROM: '7'", "side-from: 3", "side-from: zero", "side-from: 99999999", "przypięta: tak", "pinned: true",
      "Pinned:  \"yes\"", "zarchiwizowana: TAK", "archived: on", "archived:", "pinned: maybe", " pinned: true",
      "pinnedAt: 1", "zgłoszone: [2]", "ukryte: [4]", "reported: [2, 4]", "hidden: 2, 4", "ukryte:", "  - 2",
      "  - \"4\"", "- 3", "ZGŁOSZONE: [2]", "zgłoſzone: [1]", "ukryte: [2] # c", "ukryte:[2]",
      "zgłoszone: [x, -3, 2.5, 0, 99999999999]", "project: brulion", "worktree: \"/home/ala/x y\"",
      "branch: main", "computer: abc", "lista:", "- 🧑 w frontmatterze", "czas:: 2026-11-15 09:12"]

TIMES = ["czas:: 2026-11-15 09:12", "time:: 2026-11-15 21:05", "CZAS:: 2026-11-15 7:05", "czas:: wczoraj",
         "czas:: 2026-02-30 09:12", "czas:: 2026-11-15 25:00", "czas:: 2026-11-15t09:12", "Time::2026-11-15 09:12  ",
         "czas:: 0000-01-01 00:00", "czas:: 2026-11-15 09:60", "time:: 2026-03-29 02:30"]


def sentence():
    return " ".join(rng.choice(WORDS) for _ in range(rng.randint(0, 5)))


def message():
    lines = [rng.choice(["- 🧑", "- 🤖", "* 🧑", "+ 🤖", "-\t🤖", "-  🧑", "- 🧑x", "-🤖", "  - 🤖", "🧑", "- 🤖\t"])
             + rng.choice(["", " "]) + sentence()]
    if rng.random() < 0.4:
        lines.append(rng.choice(["  ", "\t", "    ", ""]) + rng.choice(TIMES))
    for _ in range(rng.randint(0, 4)):
        r = rng.random()
        indent = rng.choice(["  ", "\t", "    ", "", "  \t"])
        if r < 0.15:
            lines.append(indent + rng.choice(["```", "```luau", "~~~~", "- ```", "``` x`", "~~~"]))
        elif r < 0.25:
            lines.append("")
        elif r < 0.3:
            lines.append(indent + "- 🧑 not a message")
        else:
            lines.append(indent + sentence())
    return lines


def page():
    lines = []
    r = rng.random()
    if r < 0.6:
        lines.append(rng.choice(["---", "---", " --- ", "---x"]))
        for _ in range(rng.randint(0, 6)):
            lines.append(rng.choice(FM))
        if rng.random() < 0.9:
            lines.append(rng.choice(["---", "---", "...", " ---"]))
    if rng.random() < 0.2:
        lines.append("# Rozmowa")
    for _ in range(rng.randint(0, 5)):
        lines += message()
    text = "\n".join(lines)
    if rng.random() < 0.6:
        text += "\n"
    if rng.random() < 0.25:
        text = text.replace("\n", "\r\n")
    return text


TOKENS = ["\n", "\r\n", "\r", " ", "\t", "-", "🧑", "🤖", "`", "```", "[[", "]]", "!", ":", "#", "---", "\"", "'",
          "ż", "\u00a0", "\x00", "|", "]", "["]


def mutate(text):
    chars = list(text)
    for _ in range(rng.randint(1, 3)):
        if not chars:
            chars = list(rng.choice(TOKENS))
            continue
        i = rng.randrange(len(chars))
        op = rng.randrange(4)
        if op == 0:
            del chars[i]
        elif op == 1:
            chars.insert(i, rng.choice(TOKENS))
        elif op == 2:
            chars[i:i] = chars[i:i + rng.randint(1, 6)]
        else:
            chars = chars[:i]
    return "".join(chars)


SEEDS = [
    "---\nzadania: ignoruj\n---\n- 🧑 Co mam jutro do zrobienia? ([[Dom]])\n- 🤖 Jutro masz trzy zadania:\n\n"
    "  - zapłacić czynsz — [[Dom]]\n    - przelew\n  - oddać raport\n\n  Coś jeszcze?\n\n- 🧑 Przesuń czynsz na piątek\n",
    "- 🤖\n  ```luau\n  print(\"zażółć\")\n\n  - 🧑 not a message\n  ```\n",
    "- 🧑 Pokaż\n```\n- 🤖 inside the code\n```\n- 🤖 Gotowe\n",
    "- 🧑 Pytanie\n- 🤖 Odpowiedź\n\t- punkt\n\t\t- głębiej\n", "- 🧑 Ąę\r\n- 🤖 Óż\r\n  dalej\r\n",
    "- 🧑 Pytanie\n- 🤖 Odpowiedź\n  więcej\n- moja notatka\n", "- 🧑x\n-🤖 no space\n  - 🤖 indented\n🧑 no marker\n",
    "---\nlista:\n- 🧑 w frontmatterze\n---\n- 🤖 Odpowiedź\n", "---\n- 🧑 Pytanie\n", "",
    "---\nzadania: ignoruj\nzgłoszone: [2, 4]\nukryte: [3]\n---\n- 🧑 Ą\n- 🤖 Ę\n- 🧑 Ó\n- 🤖 Ł\n",
    "---\nreported: [2, 4]\nhidden:\n  - 4\n---\n- 🧑 A\n- 🤖 B\n- 🧑 C\n- 🤖 D\n",
    "---\nzadania: ignoruj\npartner: acp:claude\nprzypięta: tak\nfork: \"[[AI/a]]\"\n---\n"
    "- 🧑 Plan wyjazdu ([[Zakopane]])\n  czas:: 2026-11-15 09:12\n- 🤖 Pociąg o 7:15.\n  czas:: 2026-11-15 09:13\n",
    "- 🧑 Co mam jutro? ([[Dom]])\n- 🤖 Nic.\n- 🧑 A pojutrze?\n  ![[foto.png]]\n- 🤖 Też nic.\n- 🧑 A pojutrze?\n"
    "- 🧑 Zażółć\n  gęślą jaźń\n",
    "- 🧑 ↩ Podrozmowa [[AI/2026-11-22 Druga opinia]] odpowiedziała:\n\n  > Plan ma sens.\n",
]

MARKDOWN = ["Tak\r\ndobrze", "  Zażółć gęślą jaźń  ", "\n\nPierwsza\n\n- punkt\n  - podpunkt\n\n\n", "- jeden\n- dwa",
            "## Plan\ntekst", "```luau\nprint(1)\n\nprint(2)\n```", "Kod:\n~~~~\nx = 1",
            "Masz ⏰ 2026-11-16 09:00 i ⏰! 2026-11-17, (@2026-11-18 10:00) oraz ⏰ jutro",
            "To `⏰ 2026-11-16` i ``a ⏰ 2026-11-16 b``", "a ` b ⏰ 2026-11-16", "x\n```\n⏰ 2026-11-16 09:00\n```",
            "x\n- [ ] czynsz ⏰ 2026-11-16", "  \n ", "", "Co to?\n![[a.jpg]]\nA to ![[b.png|200]] tu\n![[Notatka]]",
            "![[a.jpg]]", "Plan ma sens.\n\n- pociąg o 7:15\n![[a.png]]", "żółw " * 900, "a" * 3999 + "😀😀",
            "Masz **dwa** zadania w [[Projekty/Dom|domu]] i [[Praca#Plan]]: `x` ==y==",
            "Plan:\n\n- [ ] jeden\n  - dwa\n## Nagłówek\n> cytat", "Zobacz [stronę](https://example.com)",
            "↩ Sub-conversation [[AI/a|b]] answered:\n\n> x", "↩ [[AI/Żółw.md#Koniec]] coś", "↩[[AI/a]]",
            "↩\u00a0[[AI/a]]", "↩ [[AI/a", "2026-11-15 Co mam jutro", "2026-11-15 x\n", "2026-11-15\tPlan\nB",
            "2026-11-15 \n", "Przygotuj mi proszę dokładny plan przeprowadzki z listą rzeczy do spakowania",
            "Streść [[Projekty/Dom|dom]] i **[[Praca#Plan]]** `x`!", "a/b: c? <d> | e #f ^g", "ż" * 80,
            "\n```\nkod\n```\n- Druga linia\n", "- [ ] Zadanie", "???", "...ukryty", "😀" * 40 + " koniec",
            "word " * 11 + "😀" * 20, "`![[a.jpg]]`\n```\n![[b.jpg]]\n```\n![[c.gif]]", "![[a.jpg\n![](b.jpg\n![[]]",
            "![<a b.png>](x.png) ![](data:image/png;base64,xx.png) ![[ c.GIF ]]"]

TIMESTAMPS = ["", "", "2026-11-15 09:12", "2026-03-29 02:30", "0999-01-01 00:00", "2026-11-15 23:59"]


def text():
    r = rng.random()
    if r < 0.5:
        return rng.choice(MARKDOWN)
    if r < 0.8:
        return mutate(rng.choice(MARKDOWN))
    return "\n".join(sentence() for _ in range(rng.randint(1, 4)))


class Ref:
    """A page of the corpus named by its index among the parse rows: the fixture keeps "@<n>",
    the oracle gets the page."""


def corpus():
    pages = SEEDS + [page() for _ in range(900)]
    pages += [mutate(rng.choice(pages)) for _ in range(400)]
    items = []
    for p in pages:
        items.append(("parse", p))

    def pick():
        i = rng.randrange(len(pages))
        return (f"@{i}", pages[i])
    for _ in range(500):
        items.append(("append", J([pick(), rng.choice("UA"), text(), rng.choice(TIMESTAMPS),
                                        rng.choice(["pl", "en", "de"])])))
    for m in MARKDOWN:
        items.append(("format", F.join([rng.choice("UA"), m, rng.choice(["\n", "\r\n"]), rng.choice(TIMESTAMPS),
                                        rng.choice(["pl", "en"])])))
    for _ in range(150):
        items.append(("new", F.join([text(), rng.choice(["", "Dom", " Projekty/Dom ", "  "]), rng.choice(["pl", "en"]),
                                     rng.choice(TIMESTAMPS), rng.choice(["", "pirat", " acp:codex "]),
                                     rng.choice(["", "AI/2026-11-22 Plan wyjazdu.md", "AI/a\"b", " AI/x.MD "])])))
    for _ in range(300):
        items.append(("field", J([pick(), rng.choice(["partner", "project", "branch", "Partner"]),
                                       rng.choice(["", "x", " y \n z ", "acp:claude"])])))
        items.append(("fm", J([pick(), rng.choice(["fork", "side", "side-from", " parent ", ""]),
                                    rng.choice(["", "x", "\"[[AI/a]]\"", " 3 "])])))
    for _ in range(500):
        items.append(("flag", J([pick(), str(rng.choice([0, 1, 2, 3, 4, 5, 9, -1])),
                                      str(rng.randrange(3)), rng.choice(["pl", "en"])])))
        items.append(("mark", J([pick(), rng.choice("PA"), rng.choice("01"), rng.choice(["pl", "en"])])))
    for m in MARKDOWN:
        items.append(("pictures", m))
    for _ in range(300):
        items.append(("pictures", text()))
    for m in MARKDOWN:
        items.append(("title", F.join([m, rng.choice(["pl", "en"])])))
    for _ in range(200):
        items.append(("title", F.join([text(), rng.choice(["pl", "en"])])))
    for _ in range(400):
        items.append(("cut", J([pick(), str(rng.choice([0, 1, 2, 3, 5, -1])),
                                     rng.choice(["", "AI/x", "AI/b.md", " AI/2026-11-15 Plan podróży.MD "])])))
    for _ in range(250):
        items.append(("side", J([pick(), rng.choice(["", "AI/x", "AI/2026-11-15 Plan.md"]), text(),
                                      rng.choice(TIMESTAMPS), rng.choice(["pl", "en"])])))
    for _ in range(200):
        items.append(("wake", F.join([str(rng.randrange(4)), rng.choice(["AI/x", "AI/2026-11-22 Druga opinia.md", " AI/y "]),
                                      text(), rng.choice(["pl", "en"]), str(rng.randrange(3)), str(rng.randrange(20))])))
    for _ in range(60):
        items.append(("with", F.join([text()] + [rng.choice(["a.jpg", " assets/b.png ", "", "  "])
                                                for _ in range(rng.randint(0, 3))])))
    out = []
    for m, t in items:
        if isinstance(t, tuple):
            out.append((m, t[0].encode("utf-8"), t[1].encode("utf-8")))
        else:
            out.append((m, t.encode("utf-8"), t.encode("utf-8")))
    return out


def J(fields):
    """Fields joined; a page reference stays "@<n>" in the fixture and is the page for the oracle."""
    compact = F.join(f[0] if isinstance(f, tuple) else f for f in fields)
    full = F.join(f[1] if isinstance(f, tuple) else f for f in fields)
    return (compact, full)


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    items = corpus()
    data = "".join(f"{mode} {full.hex()}\n" for mode, _, full in items).encode()
    env = dict(os.environ, TZ="UTC")
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True, env=env).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    if dump:
        os.makedirs(dump, exist_ok=True)
    with open(OUT, "w", encoding="ascii") as f:
        for i, ((mode, inp, _), answer) in enumerate(zip(items, lines)):
            raw = bytes.fromhex(answer)
            f.write(f"{mode}\t{inp.hex()}\t{hashlib.sha256(raw).hexdigest()}\n")
            if dump:
                with open(os.path.join(dump, f"{i:04}.txt"), "wb") as d:
                    d.write(raw)
    print(len(items), "inputs")


if __name__ == "__main__":
    main()
