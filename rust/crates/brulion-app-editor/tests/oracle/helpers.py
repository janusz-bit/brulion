#!/usr/bin/env python3
"""Writes tests/qt_helpers.txt.gz: inputs of the editor's helpers and what the C++ made of them.

    python3 -I tests/oracle/helpers.py <the built oracle>

The oracle is `helpers.cpp` here linked with the C++ editor libraries (see its header); it runs
with TZ=UTC. Each line of the fixture: the mode, a tab, the input as hex, a tab, the answer as hex
(UTF-8; fields joined by U+001F). The input is what the oracle read, plus — for `rules` — the
cursor and the typed count in bytes; the answer is the oracle's, plus — for `rules` — the match's
and the hit's from/to in bytes (tests/helpers_oracle.rs replays both: UTF-16 positions converted,
byte positions compared as they are).

The corpus (seeded):
* rules: texts of Polish words, emoji (astral, joined, flags), combining marks and Markdown
  (code spans and fences, formulas, comments, links, URLs, list items, headings, quotes, the
  frontmatter, CRLF) with a rule's match typed at the caret — at the end or inside the text —,
  `typed` from nothing to more than the match; rule sets of whole-word and plain rules (ties, a
  longer rule declared first, matches with Polish letters and emoji, empty replacements);
* move: outlines (nested lists in every marker style, tabs and spaces, tasks, continuation lines,
  paragraphs, headings, code, the frontmatter, blank lines, CRLF, numbered lists) with rows and
  places drawn over and past them;
* stop: pages of tasks with `:LOGBOOK:` drawers (running and closed clocks, a clock in a nested
  task, CRLF), stopped at a moment, a line kept or not.
"""
import gzip
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_helpers.txt.gz")
rng = random.Random(20261204)
F = "\x1f"


def u16(s):
    return sum(2 if ord(c) > 0xFFFF else 1 for c in s)


def b8(s):
    return len(s.encode("utf-8"))


# ---- rules -------------------------------------------------------------------------------------

RULES = [("->", "→", 0), ("<-", "←", 0), ("-->", "⟶", 0), ("(c)", "©", 0), ("teh", "the", 1),
         ("zolw", "żółw", 1), ("ż>", "ż→", 0), ("ąb", "X", 1), ("b,", "Y", 0), ("!!", "", 0),
         ("🦕>", "🦖", 0), ("é", "é", 0), ("..", "…", 0), ("ść", "Ść", 1), ("=>", "⇒", 0),
         ("x", "×", 1), ("ą", "ą", 0), (":)", "🙂", 0), ("👍👍", "🎉", 0), ("--", "—", 0),
         ("ł", "Ł", 1), ("w", "W", 1), ("ab", "AB", 1), ("1/2", "½", 0)]

WORDS = ["zażółć", "gęślą", "jaźń", "ŁÓDŹ", "żółw", "teh", "zolw", "ąb", "b", "a", "x", "🦕", "👩‍👩‍👧",
         "🇵🇱", "á", "ę", "ſ", "١٢", "_", "2", "w", "ab", "ł", "ść"]
MARKS = ["`", "``", "\\`", "$", "$$", "%%", "[[", "![[", "]]", "](", "[", "]", ")", "(", "https://",
         "www.", "WWW.", "<", ">", " ", " ", " ", "\t", "\n", "\n\n", "\r\n", "```", "~~~", "```js",
         "- ", "* ", "+ ", "1. ", "12) ", "# ", "## ", "####### ", "> ", "  ", ".", ",", "!", "—",
         " ", "　", "-", "->", "=", "/", ":", "%"]


def rule_text():
    parts = []
    for _ in range(rng.randint(0, 10)):
        parts.append(rng.choice(WORDS) if rng.random() < 0.5 else rng.choice(MARKS))
    text = "".join(parts)
    if rng.random() < 0.15:
        text = "---\ntytuł: a" + rng.choice(["", " ", "\n"]) + "\n---\n" + text
    elif rng.random() < 0.05:
        text = "---\n" + text
    return text


def rules_input():
    rules = rng.sample(RULES, rng.randint(0, 6))
    if rng.random() < 0.1 and rules:
        rules.append(rng.choice(rules))  # the same match twice: a tie
    before = rule_text()
    after = rule_text() if rng.random() < 0.3 else ""
    typed = ""
    if rules and rng.random() < 0.85:
        m, _, word = rng.choice(rules)
        cut = rng.randint(0, len(m))
        typed = m[cut:] if rng.random() < 0.7 else m
        before += m[:cut]
        if word or rng.random() < 0.2:
            typed += rng.choice([" ", ",", ".", "a", "ą", "_", "2", "́", "🦕", "—", "\n", "\t", ")"])
    else:
        typed = rng.choice(["", "a", ">", " ", "🦕"])
    text = before + typed + after
    cursor_cp = len(before + typed)
    cursor16 = u16(before + typed)
    kind = rng.random()
    if kind < 0.6:
        typed16 = u16(typed[-1:]) if typed else 0
    elif kind < 0.8:
        typed16 = u16(typed)
    elif kind < 0.9:
        # More than the typing (a paste), still at a character boundary.
        k = rng.randint(0, cursor_cp)
        typed16 = u16((before + typed)[k:])
    else:
        typed16 = rng.choice([0, cursor16 + 1, cursor16 + 5])
    if rng.random() < 0.03:
        cursor16 = u16(text) + rng.randint(1, 3)  # past the end
    # Bytes: the typed text's start as a byte offset (a count past the caret stays past it).
    full16 = text.encode("utf-16-le")
    if cursor16 <= u16(text):
        cursor_b = b8(full16[: 2 * cursor16].decode("utf-16-le"))
    else:
        cursor_b = b8(text) + (cursor16 - u16(text))
    if typed16 <= cursor16 and cursor16 <= u16(text):
        typed_b = cursor_b - b8(full16[: 2 * (cursor16 - typed16)].decode("utf-16-le"))
    else:
        typed_b = cursor_b + (typed16 - cursor16)
    spec = "\x1e".join(f"{m}\x1d{r}\x1d{w}" for m, r, w in rules)
    return [text, str(cursor16), str(typed16), spec], [str(cursor_b), str(typed_b)], text


def byte_hit(text, field):
    if field == "-":
        return "-"
    frm, to, _ = field.split(",", 2)
    units = text.encode("utf-16-le")
    return f"{b8(units[: 2 * int(frm)].decode('utf-16-le'))},{b8(units[: 2 * int(to)].decode('utf-16-le'))}"


# ---- move --------------------------------------------------------------------------------------

ITEM_WORDS = ["owoce", "jabłka", "gruszki", "warzywa", "marchew", "seler", "zioła", "Zażółć gęślą",
              "🦕 dino", "á", "zadanie ^id1", "DONE zrobione", "TODO plan", "**gruby**", "[[Dom]]",
              "`kod`", "$x$", "żółw 🇵🇱", "x"]


def outline():
    eol = "\r\n" if rng.random() < 0.15 else "\n"
    indent = rng.choice(["\t", "  ", "    "])
    lines = []
    depths = []  # each row's depth, as far as the generator knows it
    if rng.random() < 0.15:
        lines += ["---", "tytuł: Zakupy", "---"]
        depths.append(0)
    depth = 0
    n = rng.randint(1, 9)
    numbered = rng.random() < 0.2
    for k in range(n):
        r = rng.random()
        if r < 0.1 and depth == 0:
            lines.append(rng.choice(["Akapit źdźbło.", "# Nagłówek", "```\nkod\n```", "> cytat"]))
            lines.append("")
            depths.append(0)
            continue
        if r < 0.15:
            lines.append("")
        depth = max(0, min(depth + rng.choice([-2, -1, 0, 0, 1, 1]), 3))
        if rng.random() < 0.03:
            depth = min(depth + 2, 4)  # a jump the outline does not have
        marker = f"{k + 1}." if numbered else rng.choice(["-", "-", "*", "+", "1.", "2)"])
        task = rng.choice(["", "", "[ ] ", "[x] "])
        lines.append(indent * depth + f"{marker} {task}{rng.choice(ITEM_WORDS)}")
        depths.append(depth)
        if rng.random() < 0.1:
            lines.append(indent * depth + "  ciąg dalszy")
    text = eol.join(line for chunk in lines for line in chunk.split("\n"))
    if rng.random() < 0.9:
        text += eol
    return text, depths


def move_input(text, depths):
    rows = len(depths)
    if rng.random() < 0.1:
        # Anywhere, past the rows too.
        first = rng.randint(0, rows + 1)
        last = rng.randint(0, rows + 1)
        return [text, str(first), str(last), str(rng.randint(0, rows + 2)), str(rng.randint(0, 5))]
    first = rng.randint(0, rows - 1)
    last = min(first + rng.choice([0, 0, 0, 1, 2]), rows - 1)
    gap = rng.randint(0, rows)
    above = depths[gap - 1] if gap > 0 else 0
    depth = max(0, above + rng.choice([-2, -1, 0, 0, 1, 1])) if gap > 0 else 0
    return [text, str(first), str(last), str(gap), str(depth)]


# ---- stop --------------------------------------------------------------------------------------

def stamp(d, h, m, s):
    names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    import datetime
    day = datetime.date(2026, 11, d)
    return f"{day.isoformat()} {names[day.weekday()]} {h:02d}:{m:02d}:{s:02d}"


def stop_input():
    eol = "\r\n" if rng.random() < 0.2 else "\n"
    lines = []
    for _ in range(rng.randint(1, 5)):
        depth = rng.choice([0, 0, 1])
        ind = "\t" * depth
        lines.append(ind + rng.choice(["- DOING ", "- [ ] ", "- TODO ", "- [x] ", "- "]) + rng.choice(ITEM_WORDS))
        if rng.random() < 0.7:
            lines.append(ind + "  :LOGBOOK:")
            for _ in range(rng.randint(0, 3)):
                d, h = rng.randint(1, 5), rng.randint(0, 22)
                if rng.random() < 0.5:
                    lines.append(ind + f"  CLOCK: [{stamp(d, h, 0, 0)}]")
                else:
                    lines.append(ind + f"  CLOCK: [{stamp(d, h, 0, 0)}]--[{stamp(d, h + 1, 5, 0)}] =>  01:05:00")
            lines.append(ind + "  :END:")
    text = eol.join(lines) + eol
    now = f"2026-11-0{rng.randint(1, 6)} {rng.randint(0, 23):02d}:{rng.randint(0, 59):02d}:{rng.randint(0, 59):02d}"
    keep = rng.choice([-1, -1, 0, 1, 2, 4, 5, 9])
    return [text, now, str(keep)]


def main():
    oracle = sys.argv[1]
    cases = []
    for _ in range(3000):
        fields, extra, text = rules_input()
        cases.append(("rules", fields, extra, text))
    while sum(1 for c in cases if c[0] == "move") < 6000:
        text, depths = outline()
        for _ in range(6):
            cases.append(("move", move_input(text, depths), [], None))
    for _ in range(600):
        cases.append(("stop", stop_input(), [], None))
    feed = "".join(f"{mode} {F.join(fields).encode('utf-8').hex()}\n" for mode, fields, _, _ in cases)
    env = {"TZ": "UTC", "PATH": os.environ.get("PATH", ""), "QT_QPA_PLATFORM": "offscreen",
           "XDG_CONFIG_HOME": "/tmp/claude-1000/ho/config", "XDG_DATA_HOME": "/tmp/claude-1000/ho/data",
           "XDG_CACHE_HOME": "/tmp/claude-1000/ho/cache"}
    run = subprocess.run([oracle], input=feed.encode(), capture_output=True, env=env, check=True)
    answers = run.stdout.decode().splitlines()
    assert len(answers) == len(cases), (len(answers), len(cases))
    out = []
    moved = 0
    for (mode, fields, extra, text), answer in zip(cases, answers):
        a = bytes.fromhex(answer).decode("utf-8")
        if mode == "rules":
            parts = a.split(F)
            a = F.join(parts + [byte_hit(text, parts[0]), byte_hit(text, parts[1])])
        if mode == "move" and not a.startswith("-"):
            moved += 1
        line_in = F.join(fields + extra).encode("utf-8").hex()
        out.append(f"{mode}\t{line_in}\t{a.encode('utf-8').hex()}\n")
    with gzip.open(OUT, "wt", compresslevel=9) as f:
        f.writelines(out)
    print(f"{len(out)} inputs ({moved} moves planned) -> {OUT}")


if __name__ == "__main__":
    main()
