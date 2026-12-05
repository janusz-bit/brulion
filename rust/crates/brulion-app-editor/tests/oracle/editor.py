#!/usr/bin/env python3
"""Generates edit scripts for the editor's differential test and records the C++ answers.

    python3 -I editor.py <editor-oracle binary> <count> <out.txt.gz> [seed]

Each script is a page (Polish text, emoji, combining marks, nested lists, tasks, headings, code
fences, tables, quotes, frontmatter, CRLF) and 4–30 operations of the C++ oracle's set
(tests/oracle/editor.cpp's header). The oracle runs them through the real PageController +
FakeEditorHost (TZ=UTC, offscreen); every output line is "<script hex>\t<answer hex>" —
tests/editor_oracle.rs replays the scripts and compares every step's dump byte for byte.
"""

import gzip
import os
import random
import subprocess
import sys
import tempfile

WORDS = [
    "Zażółć", "gęślą", "jaźń", "źdźbło", "Łódź", "pięć", "ćma", "żółw", "kot", "dom", "remont",
    "płytki", "łazienka", "Kraków", "naïve", "café", "é", "äb", "😀", "👍🏽", "🇵🇱",
    "👨‍👩‍👧", "日本", "x", "ab", "", "1", "42", "**pogrubienie**", "*kursywa*", "`kod`",
    "[[Inna]]", "[[Nieistniejąca strona]]", "#tag", "#projekt/dom", "((inny1))", "==zaznacz==",
    "📅 2026-10-16", "⏰ 2026-10-15 18:00", "🔁 every week", "⏫", "^abc123", "https://example.com",
    "`= 2 + 2`", "~~skreśl~~", "$x^2$", "[[2026-10-16]]", "->", "<b>", "&amp;",
]

LINES = [
    "- {}", "- {} {}", "\t- {}", "\t\t- {} {}", "- [ ] {}", "- [x] {} ✅ 2026-10-12", "\t- [ ] {}",
    "- TODO {}", "- DOING {}", "* {}", "1. {}", "2) {}", "{}", "{} {} {}", "# {}", "## {}",
    "### {} {}", "> {}", "> [!tip] {}", "---", "- # {}", "- > {}", "- {}\n  {}", "key:: {}",
    "collapsed:: true", "| a | b |\n| --- | --- |\n| {} | {} |", "```js\n{}\n```", "```calc\nx = 2\nx * 3\n```",
    "```\n{}", "$$\n{}\n$$", "", "", "<div>{}</div>", "- {} ^blk{}",
    "```query\ntype:tasks status:open tag:zakupy -tag:dom \"dwa słowa\"\n```", "```query\n{}\n```",
    "![[łazienka-szkic.png]]", "- ![[{}.png]] ![alt](assets/kot.jpg)", "| x | y |\n| --- | ---: |\n| 2 | =[x]*3 |\n| {} | =sum(above) |",
    "- [ ] {} 📅 2026-10-10", "- [ ] {} ⏰ 2026-10-15 08:00", "- [ ] {} ⏰! 2026-10-14 18:00", "liczba:: 12",
    "```calc\na = 2\nb = a * 3\n```", "Wynik: `= 3 * 4` i `= a + 1`",
]


def word(rng):
    return rng.choice(WORDS)


def text(rng, n=3):
    return " ".join(word(rng) for _ in range(rng.randint(0, n)))


def page(rng):
    parts = []
    if rng.random() < 0.2:
        parts.append(rng.choice([
            "---\ntags: [projekt]\n---",
            "---\nbrulion: document\n---",
            "---\nbrulion: outline\nstatus: w toku\n---",
            "---\ntytuł: Zażółć\n---",
            "---\ntags: [dom, zakupy]\naliases: [Łazienka]\nbudżet: 12000\nzrobione: true\ndata: 2026-10-16\n---",
            "status:: w toku\nliczba:: 7",
            "---\nopis: |\n  wiele\n  linii\nlista:\n  - a\n  - '[[Inna]]'\n---",
        ]))
    for _ in range(rng.randint(0, 12)):
        tpl = rng.choice(LINES)
        parts.append(tpl.format(*[word(rng) for _ in range(tpl.count("{}"))]))
    body = "\n".join(parts)
    if rng.random() < 0.8 and body:
        body += "\n"
    if rng.random() < 0.15:
        body = body.replace("\n", "\r\n")
    if rng.random() < 0.05:
        body = "﻿" + body
    return body


def op(rng):
    r = lambda: rng.randint(-1, 9) if rng.random() < 0.1 else rng.randint(0, 7)
    k = lambda: rng.randint(-1, 25) if rng.random() < 0.15 else rng.randint(0, 12)
    choice = rng.random()
    kt = lambda: rng.randint(0, 25) if rng.random() < 0.15 else rng.randint(0, 12)
    typing = [
        lambda: ["e", r(), k()],
        lambda: ["t", r(), kt(), rng.randint(0, 3), rng.choice([text(rng, 2), word(rng), " ", "[ ] ", "```",
                                                             "\n", "- ", "#", "**", "->"])],
        lambda: ["t", r(), kt(), 0, word(rng)],
        lambda: ["t", r(), kt(), rng.randint(1, 4), ""],
        lambda: ["S", r(), k()],
        lambda: ["S", r(), -1],
    ]
    structure = [
        lambda: ["s"], lambda: ["B", r()], lambda: ["D", r()], lambda: ["L", r()], lambda: ["T", r()],
        lambda: [">", r()], lambda: ["<", r()], lambda: ["^", r()], lambda: ["v", r()],
        lambda: ["x", r()], lambda: ["c", r()],
        lambda: ["X", r(), rng.choice(["todo", "doing", "done", "cancelled", "deferred", "", "zły"])],
        lambda: ["d", r()], lambda: ["i", r(), text(rng, 2)], lambda: ["a"],
        lambda: ["z", r()], lambda: ["Z"], lambda: ["f", r()], lambda: ["F", rng.randint(0, 1)],
        lambda: ["u"], lambda: ["u"], lambda: ["U"],
        lambda: ["m", rng.choice(["outline", "document", "zły"])],
        lambda: ["W"],
        lambda: ["r", r(), r()], lambda: ["C"],
        lambda: ["k", r(), k(), rng.choice(["📅 2026-10-20", "⏫", "#zakupy", "🔁 every day"])],
        lambda: ["g", r(), k(), k(), word(rng)],
        lambda: ["M", r(), rng.choice(["- nowy {}", "## {}", "{}\n\n- a\n\t- b", "| x |\n| - |\n| {} |"])
                 .format(word(rng))],
    ]
    rare = [
        lambda: ["w", page(rng)],
        lambda: ["o", 1], lambda: ["o", 0],
        lambda: ["O", page(rng)],
    ]
    if choice < 0.45:
        return rng.choice(typing)()
    if choice < 0.95:
        return rng.choice(structure)()
    return rng.choice(rare)()


def script(rng):
    ops = [page(rng)]
    for _ in range(rng.randint(4, 30)):
        ops.append("\x1f".join(str(x) for x in op(rng)))
    return "\x1e".join(ops)


def main():
    oracle, count, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    rng = random.Random(int(sys.argv[4]) if len(sys.argv) > 4 else 20261204)
    scripts = [script(rng) for _ in range(count)]
    env = dict(os.environ, TZ="UTC", QT_QPA_PLATFORM="offscreen")
    with tempfile.TemporaryDirectory(prefix="eo", dir="/tmp/claude-1000") as tmp:
        for d in ("h", "c", "d", "r"):
            os.makedirs(os.path.join(tmp, d), exist_ok=True)
        env.update(HOME=os.path.join(tmp, "h"), XDG_CONFIG_HOME=os.path.join(tmp, "c"),
                   XDG_DATA_HOME=os.path.join(tmp, "d"), XDG_RUNTIME_DIR=os.path.join(tmp, "r"))
        with tempfile.NamedTemporaryFile(prefix="eo-in", dir="/tmp/claude-1000") as inp:
            inp.write("".join(s.encode().hex() + "\n" for s in scripts).encode())
            inp.flush()
            inp.seek(0)
            answers = subprocess.run([oracle], stdin=inp, capture_output=True, env=env, check=True,
                                     cwd=tmp).stdout.decode().split("\n")
    answers = [a for a in answers if a]
    assert len(answers) == len(scripts), (len(answers), len(scripts))
    with gzip.open(out, "wt") as f:
        for s, a in zip(scripts, answers):
            f.write(s.encode().hex() + "\t" + a + "\n")


if __name__ == "__main__":
    main()
