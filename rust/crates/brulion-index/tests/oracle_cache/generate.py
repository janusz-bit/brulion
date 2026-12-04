#!/usr/bin/env python3
"""Writes tests/data/qt_oracle_cache.txt.gz: inputs of the index cache's codec and what the C++
module made of them.

    python3 -I tests/oracle_cache/generate.py <the built oracle>

The oracle is `oracle.cpp` here linked with the C++ core modules (see its header), run with
TZ=UTC. Each line of the fixture: the mode, a tab, the fields of the input as hex (joined by
tabs), a tab, the SHA-256 of the answer line (hex text, or "-") — what tests/indexcache_oracle.rs
computes the same way — or, for `redecode`, the answer itself.

The corpus (seeded): notes made of every construct the parser files in a record — frontmatter
with nested values, Logseq properties, tasks with every token, reminders, logbooks with clocks,
links of every kind, block ids, tags, callouts, tables, fences, math, comments, HTML — with
Polish text, astral characters (emoji, 𝔸) and combining marks, in LF, CRLF and CR; their record
bodies mutated (flipped bytes, cut, grown, numbers rewritten) and decoded again, also for other
texts; and whole cache files of small indexes (no search section).
"""
import gzip
import hashlib
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "data", "qt_oracle_cache.txt.gz")
rng = random.Random(20261204)

WORDS = ["Zażółć", "gęślą", "jaźń", "żółw", "Łódź", "źdźbło", "ąćęłńóśźż", "🦕", "😀", "𝔸", "á",
         "é̂", "ſ", "K", "x", "plan", "Dom", "kot", "—", "…", " ", "\t", "  ", "1", "42",
         "3,14", "**pogrubione**", "`kod`", "==zaznaczone==", "~~skreślone~~", "$x^2$", "%%ukryty%%", "<b>",
         "&amp;", "\\", "|", "[", "]", "(", ")", ":", "::", "#", "^", "!"]

TAGS = ["#tag", "#Żółw", "#praca/raport", "#[[Mój tag]]", "#🦕", "#a1", "#Dom/Remont", "#x_y-z", "#ąę"]
LINKS = ["[[Strona]]", "[[Strona|alias]]", "[[Strona#Nagłówek]]", "[[Strona#^blok]]", "![[obraz.png]]",
         "![[Notatka#^id|osadzenie]]", "[md](Inna%20strona.md)", "<https://example.com>", "https://przykład.pl",
         "[C#](C%23.md)", "((abc123))", "{{embed ((abc123))}}", "[[ ]]", "[[]]", "[[#^tabela]]",
         "[[Łódź/Żółw 🦕]]", "![[𝔸.pdf#page=3]]", "[[a\\|b]]", "[x](https://e.pl/ż)", "[[journals/2026-10-28]]"]
DATES = ["2026-10-20", "2026-11-01", "2026-02-28", "2024-02-29", "1999-12-31", "2026-12-24"]
TOKENS = ["📅 {d}", "⏳ {d}", "🛫 {d}", "➕ {d}", "✅ {d}", "❌ {d}", "🔁 every week", "🔁 every day",
          "🔁 every month on the 1st", "⏫", "🔼", "🔽", "⏬", "🔺", "🆔 abc12", "⛔ abc12,def34", "⏰ {d} 08:30",
          "⏰! {d}", "⏰ {d} 21:05", "(@{d} 10:00)", "^id-{n}", "^blok"]
MARKERS = ["- ", "* ", "+ ", "1. ", "2) ", "- [ ] ", "- [x] ", "- [/] ", "- [-] ", "- [>] ", "- [?] ",
           "- TODO ", "- DOING ", "- DONE ", "- LATER ", "- NOW ", "- CANCELED ", "", "> ", "## ", "# ",
           "### ", "\t- ", "  - ", "    - ", "      - "]


def words(lo=0, hi=6):
    return " ".join(rng.choice(WORDS) for _ in range(rng.randint(lo, hi)))


def line():
    parts = [words(0, 4)]
    for _ in range(rng.randint(0, 3)):
        parts.append(rng.choice(TAGS + LINKS + [t.format(d=rng.choice(DATES), n=rng.randint(1, 9))
                                                for t in TOKENS]))
        parts.append(words(0, 2))
    return rng.choice(MARKERS) + " ".join(p for p in parts if p)


def frontmatter():
    items = rng.sample([
        "title: Tytuł z „cudzysłowem”", "tags: [a, Żółw, b/c]", "tags:\n  - projekt\n  - Dom/Remont",
        "aliases: [Alias Jeden, \"Alias, Dwa\"]", "aliases:\n  - Ćma\n  - 🦕", "liczba: -12", "ułamek: 3.5e2",
        "prawda: True", "pusto: null", "puste:", "lista:\n  - 1\n  - dwa\n  - 3.0", "data: 2026-10-20",
        "mapa:\n  zagnieżdżona:\n    klucz: wartość\n  lista:\n    - 1", "brulion: outline", "cssclasses: [a]",
        "link: \"[[Łódź]]\"", "ważne: tak", "status: w toku", "Key: K"], rng.randint(1, 6))
    return "---\n" + "\n".join(items) + "\n---\n"


def note():
    out = []
    if rng.random() < 0.35:
        out.append(frontmatter())
    if rng.random() < 0.2:
        out.append("tags:: Książki, fantastyka\nalias:: Lektury, [[Czytanie]]\n\n")
    for _ in range(rng.randint(0, 14)):
        r = rng.random()
        if r < 0.55:
            out.append(line() + "\n")
        elif r < 0.62:
            out.append("  " * rng.randint(0, 2) + "klucz:: " + words(0, 2) + "\n")
        elif r < 0.67:
            out.append("```" + rng.choice(["", "python", "calc", "query"]) + "\n" + words() + "\n```\n")
        elif r < 0.71:
            out.append("> [!note] " + words() + "\n> " + line() + "\n")
        elif r < 0.75:
            out.append("| a | " + words(1, 2) + " |\n|---|---|\n| " + words(1, 2) + " | c |\n")
        elif r < 0.79:
            out.append("- [ ] zegar\n  :LOGBOOK:\n  CLOCK: [2026-11-10 Tue 10:00]--[2026-11-10 Tue 11:30] =>  1:30\n"
                       + rng.choice(["  CLOCK: [2026-11-12 Thu 09:00]\n", ""]) + "  :END:\n")
        elif r < 0.82:
            out.append("$$\n" + words() + "\n$$\n")
        elif r < 0.85:
            out.append("<div>\n" + words() + "\n</div>\n")
        elif r < 0.88:
            out.append("Tytuł " + words(0, 2) + "\n" + rng.choice(["===", "---"]) + "\n")
        elif r < 0.91:
            out.append("%%\n" + line() + "\n%%\n")
        elif r < 0.94:
            out.append("\n")
        else:
            out.append(words() + " ^p" + str(rng.randint(1, 99)) + "\n\n")
    text = "".join(out)
    eol = rng.random()
    if eol < 0.15:
        text = text.replace("\n", "\r\n")
    elif eol < 0.2:
        text = text.replace("\n", "\r")
    elif eol < 0.25 and text.endswith("\n"):
        text = text[:-1]
    return text


def path():
    r = rng.random()
    if r < 0.15:
        return "journals/%s.md" % rng.choice(DATES)
    folder = rng.choice(["", "", "Projekty/", "Łódź/Żółw/", "a/b/c/", "🦕/"])
    return folder + rng.choice(["Notatka", "Żółw", "Plan 🦕", "𝔸lfa", "Zażółć gęślą", "x"]) + str(rng.randint(0, 999)) + ".md"


def hx(s):
    return s.encode("utf-8", "surrogatepass").hex()


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def mutate(body):
    b = bytearray(body)
    kind = rng.randrange(6)
    if not b:
        return bytes([rng.randrange(256)])
    if kind == 0:
        for _ in range(rng.randint(1, 3)):
            i = rng.randrange(len(b))
            b[i] ^= 1 << rng.randrange(8)
    elif kind == 1:
        b = b[:rng.randrange(len(b))]
    elif kind == 2:
        b += bytes(rng.randrange(256) for _ in range(rng.randint(1, 4)))
    elif kind == 3:
        i = rng.randrange(len(b))
        b[i] = rng.choice([0, 1, 2, 3, 0x7f, 0x80, 0xff])
    elif kind == 4:
        i = rng.randrange(len(b))
        b[i:i + 1] = rng.choice([b"\xff\xff\xff\xff\x0f", b"\x80\x80\x80\x80\x08", b"\xff" * 10, b"\x01", b"\x00"])
    else:
        i = rng.randrange(len(b))
        b[i] = (b[i] + rng.choice([-2, -1, 1, 2])) % 256
    return bytes(b)


def main():
    oracle = subprocess.Popen([sys.argv[1]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                              env=dict(os.environ, TZ="UTC"))

    def ask(fields):
        oracle.stdin.write("\t".join(fields) + "\n")
        oracle.stdin.flush()
        return oracle.stdout.readline().rstrip("\n")

    rows = []
    notes = []
    for _ in range(4000):
        p, c = path(), note()
        answer = ask(["note", hx(p), hx(c)])
        rows.append("note\t%s\t%s\t%s" % (hx(p), hx(c), sha(answer)))
        if answer != "-":
            notes.append((p, c, bytes.fromhex(answer)))
    for _ in range(6000):
        p, c, body = rng.choice(notes)
        if rng.random() < 0.15:
            # Decoded for another text: another note of any length, or this one changed in place.
            other = rng.choice(notes)[1] if rng.random() < 0.5 else "".join(
                ch if rng.random() > 0.05 else rng.choice(["\n", "ż", "a", "🦕"]) for ch in c)
            c, b = other, body
        else:
            b = mutate(body) if rng.random() < 0.9 else body
        answer = ask(["redecode", hx(p), hx(c), b.hex()])
        # The answer itself: where Rust cannot carry a null string or a value the C++ reads, the
        # test compares what both decode it to.
        rows.append("redecode\t%s\t%s\t%s\t%s" % (hx(p), hx(c), b.hex(), answer))
    for _ in range(150):
        n = rng.randint(0, 12)
        seen = set()
        fields = []
        for _ in range(n):
            p = path()
            if p in seen:
                continue
            seen.add(p)
            c = note()
            size = -1 if rng.random() < 0.1 else len(c.encode())
            fields += [hx(p), hx(c), str(size), str(rng.randint(-5, 1_800_000_000_000))]
        answer = ask(["file", str(len(fields) // 4)] + fields)
        rows.append("file\t%d\t%s\t%s" % (len(fields) // 4, "\t".join(fields), sha(answer)))
    fingerprint = ask(["fingerprint"])
    rows.append("fingerprint\t%s" % sha(fingerprint))
    oracle.stdin.close()
    oracle.wait()
    with gzip.open(OUT, "wt", encoding="utf-8") as f:
        f.write("\n".join(rows) + "\n")
    print(len(rows), "rows")


if __name__ == "__main__":
    main()
