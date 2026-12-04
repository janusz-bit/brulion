#!/usr/bin/env python3
"""Writes tests/qt_blocktext.txt.gz: inputs of blocktext / blockmargin and what the C++ made of them.

    python3 -I tests/oracle/blocktext.py <the built oracle> <a fresh folder for HOME and XDG_*>

The oracle is `blocktext.cpp` here linked with the C++ editor and core (see its header); it runs
with TZ=UTC and HOME / XDG_* in the given folder. Each line of the fixture: the mode, a tab, the
input as hex, a tab, the answer as hex (the format `blocktext.cpp` and `tests/blocktext_oracle.rs`
share), gzip-compressed.

The corpus (seeded): notes made of list items (markers, indentation, tabs, task markers),
paragraphs, headings, fenced code (calc, query, math, mermaid, view, unclosed, widened, with ids
and properties after them), quotes and callouts, tables, YAML frontmatter and page properties,
display formulas, embeds and transclusions, tokens (dates, reminders, recurrence, priorities,
Logseq planning) in Polish text with emoji and combining marks, line endings \\n, \\r\\n, \\r;
the completion triggers at every position of a line; line endings of edited text; source edits;
token chips at every range a token could start; queries, frontmatter, slash filters, table cells.
"""
import gzip
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_blocktext.txt.gz")
rng = random.Random(20261204)
F = "\x1f"

WORDS = ["Zażółć", "gęślą", "jaźń", "żółw", "ŁÓDŹ", "Kupić", "mleko", "e\u0301", "a\u0308\u0301", "😀", "👍🏽",
         "🇵🇱", "👨\u200d👩\u200d👧", "\u00a0", "x", "[[Dom]]", "[[Dom|dom]]", "[[2026-10-14]]", "[[Projekty/Ż#Plan]]",
         "((abc123))", "!((abc123))", "![[a.png]]", "![[Szkic.excalidraw.md]]", "![[Strona]]", "![[Strona#Sekcja]]",
         "![[#^kod1]]", "![[wykład.pdf#page=3]]", "![a](https://example.com/a.png)", "![x](assets/plan.JPG)",
         "![d](data:image/png;base64,AA)", "![](https://example.com/a\\_b.png \"t\")", "[l](https://e.pl)", "#tag",
         "#żółty/kot", "`kod`", "`📅 2026-10-16`", "**b**", "==y==", "%%k%%", "📅 2026-10-16", "📅 2026-10-13",
         "⏳ 2026-10-18 09:00", "🛫 2026-10-20", "➕ 2026-10-01", "✅ 2026-10-14", "❌ 2026-10-14",
         "⏰ 2026-10-15 09:00", "⏰! 2026-10-19 16:00", "⏰ 2026-10-14", "(@2026-10-15 08:00)", "🔁 every week",
         "🔁 co tydzień", "🔁 every day when done", "⏫", "🔽", "🔺", "[#A]", "📅 2026-13-45", "📆 2026-10-20",
         "^kod123", "@jutro", "/prz", "{{ext:sil}}", "{{", "$x$", "<br>", "|", "key:: v", "a::b", "-", "—", "…"]

INDENTS = ["", "", "", "  ", "\t", "    ", "  \t", " "]
MARKERS = ["- ", "- ", "* ", "+ ", "1. ", "-\t", "- [ ] ", "- [x] ", "- [/] ", "- [-] ", "- [>] ", "- TODO ",
           "- DONE ", "- [ ]", "- ## ", "- > ", "- > [!tip] ", "- ```js", "- ```calc", "- | a | b |"]


def words(lo=0, hi=6):
    return " ".join(rng.choice(WORDS) for _ in range(rng.randint(lo, hi)))


def fence_block(indent=""):
    char = rng.choice(["`", "`", "~"])
    length = rng.choice([3, 3, 3, 4, 5])
    lang = rng.choice(["", "js", "calc", "query", "math", "latex", "mermaid", "chart", "view", "dataview", "Mermaid",
                       "python {.numberLines}", "{.x}", " js x"])
    lines = [indent + char * length + lang]
    for _ in range(rng.randint(0, 3)):
        lines.append(indent + rng.choice(["x = 1", "let a = 'żółw';", "```", "~~~", "``", "$$", words(0, 3),
                                          "type:tasks status:open", "graph TD", ""]))
    r = rng.random()
    if r < 0.75:
        lines.append(indent + rng.choice(["", "", " ", "\t"]) + char * rng.choice([length, length, length + 1,
                                                                                    max(3, length - 1)])
                     + rng.choice(["", "", " ", "\u00a0", "x"]))
        r2 = rng.random()
        if r2 < 0.2:
            lines.append(indent + "^kod" + str(rng.randint(1, 9)))
        elif r2 < 0.3:
            lines.append(indent + "id:: 650f1c2a-0000-4000-8000-000000000001")
        elif r2 < 0.4:
            lines.append(indent + words(1, 3))
        elif r2 < 0.45:
            lines.append(indent + rng.choice(["", " \t"]) + "\u00a0^kod1")
    return lines


def note():
    lines = []
    if rng.random() < 0.15:
        lines.append("---")
        for _ in range(rng.randint(0, 4)):
            lines.append(rng.choice(["tytuł: Remont", "tags: [projekt, dom]", "brulion: document", "brulion: outline",
                                     "  brulion: x", "# komentarz", "żółw", "data: 2026-10-14", "liczba: 3.5",
                                     "lista:", "  - a", "gotowe: true", "autor: \"[[Lem]]\"", ""]))
        if rng.random() < 0.85:
            lines.append(rng.choice(["---", "---", "..."]))
    elif rng.random() < 0.08:
        lines.append(rng.choice(["typ:: plan", "autor:: [[Lem]]", "brulion:: document", "tags:: a, b"]))
    for _ in range(rng.randint(1, 8)):
        r = rng.random()
        indent = rng.choice(INDENTS)
        if r < 0.4:
            lines.append(indent + rng.choice(MARKERS) + rng.choice(["", " "]) + words())
            if rng.random() < 0.15:
                lines.append(indent + "  " + rng.choice(["DEADLINE: <2026-10-12 Mon>", "SCHEDULED: <2026-10-15 Thu>",
                                                         "collapsed:: true", words(1, 3)]))
        elif r < 0.55:
            lines.extend(fence_block(indent if rng.random() < 0.3 else ""))
        elif r < 0.65:
            lines.append(words(1, 8))
        elif r < 0.7:
            lines.append(rng.choice(["#", "##", "###", "#######", " #"]) + rng.choice([" ", "", "\t"]) + words(0, 3))
        elif r < 0.77:
            lines.append(rng.choice(["> ", ">", "> [!note] ", "> [!WARNING]- ", "  > "]) + words(0, 4))
            if rng.random() < 0.5:
                lines.append("> " + words(0, 3))
        elif r < 0.82:
            lines.extend(["| a | ż |", "|---|:-:|", "| " + words(1, 2) + " | 2<br/>3 |"])
        elif r < 0.86:
            lines.extend(["$$", rng.choice(["x^2", "```", "~~~"]), rng.choice(["$$", "", "x"])])
        elif r < 0.9:
            lines.append(rng.choice(["---", "***", "___"]))
        elif r < 0.93:
            lines.append("<div>" + words(0, 2) + "</div>")
        else:
            lines.append("")
    eol = rng.choice(["\n"] * 8 + ["\r\n", "\r"])
    text = eol.join(lines)
    if rng.random() < 0.8:
        text += eol
    return text


def edit_text():
    return rng.choice(["", "x", "ż\n```", "```\n", "a\n````\nb", words(0, 3), "```js\nkod", "~~~~\n", "[ ] zadanie"])


def line_text():
    pieces = ["[[", "![[", "]]", "|", "((", "!((", "))", "#", "/", "@", "(@", "{{", "{{ext:", "\\{{", "}}", "`",
              " ", " ", "\t", "📅 ", "⏳ ", "🛫 ", "⏰ ", "⏰! ", "⏰\ufe0f ", "2026-10-15", "09:00", "jutro", "o 9",
              "Łaz", "żółw", "😀", "e\u0301", "C#", "x", "http://", "a/b", "jan@example.com", "\n", ")", "(", "ąę/ś"]
    return "".join(rng.choice(pieces) for _ in range(rng.randint(0, 14)))


def utf16_len(s):
    return len(s.encode("utf-16-le")) // 2


def utf16_positions(s):
    """UTF-16 positions at character boundaries."""
    out = [0]
    p = 0
    for c in s:
        p += 2 if ord(c) > 0xFFFF else 1
        out.append(p)
    return out


def shown(s):
    return s.replace("\r\n", "\n").replace("\r", "\n")


def eol_text():
    pieces = ["wiersz", "żółw", "😀", "e\u0301", " ", "\n", "\r\n", "\r", "\n\n", "\r\r\n", "\ufeff", "x"]
    return "".join(rng.choice(pieces) for _ in range(rng.randint(0, 12)))


def inputs():
    out = []
    for _ in range(1400):
        out.append(("doc", note() + F + edit_text()))
    for _ in range(500):
        out.append(("trig", line_text() + rng.choice(["", "\n" + line_text()])))
    for _ in range(300):
        original = eol_text()
        s = shown(original)
        r = rng.random()
        if r < 0.5:
            k = rng.randint(0, len(s))
            edited = s[:k] + rng.choice(["", "ą", "\n", "x\ny", "😀", "\n\n"]) + s[k + rng.randint(0, 2):]
        else:
            edited = shown(eol_text())
        out.append(("rle", original + F + edited + F + rng.choice(["\n", "\r\n", "\r"])))
    for _ in range(500):
        original = eol_text()
        positions = utf16_positions(shown(original))
        a, b = rng.choice(positions), rng.choice(positions)
        frm, to = min(a, b), max(a, b)
        if rng.random() < 0.05:
            to += rng.randint(1, 3)
        inserted = rng.choice(["", "ż", "\n", "zażółć\ngęślą", "😀", "\n\n", " ", "\r\nx\r\n", "x\r", "a\nb"])
        out.append(("sedit", F.join([original, str(frm), str(to - frm), inserted,
                                     rng.choice(["\n", "\r\n", "\r"])])))
    for _ in range(200):
        text = rng.choice(["", "Kupić mleko", "Kupić  mleko", "x", "żółw 😀 kot", " a\tb ", "e\u0301x"])
        cursor = rng.choice(utf16_positions(text) + [utf16_len(text) + 5])
        out.append(("insert", F.join([text, str(cursor), rng.choice(["📅 2026-10-16", "⏫", "⏰ 2026-10-15", "y"])])))
    for _ in range(300):
        body = " ".join(rng.choice(WORDS + ["[ ]", "TODO", "a ⏰ 2026-10-15 09:00 b", "(@2026-10-15)",
                                            "SCHEDULED: <2026-10-15 Thu>", "\nDEADLINE: <2026-10-20 Tue 10:00>",
                                            "🔁 every week on Monday"])
                        for _ in range(rng.randint(1, 6)))
        out.append(("chip", body))
    for _ in range(200):
        parts = ["type:tasks", "status:open,doing", "-tag:praca", "\"żółty kot\"", "pilne", "tag::dom", "ż:", "-",
                 "\"a b", "kot\"", "a:b:c", "Żółw:Ł", "x\ny", "\t", "view:table", "widok:lista", "\"\"", "1:2",
                 "-x:", "k:\"v w\""]
        out.append(("query", rng.choice([" ", "  ", "\t", "\n", "\r\n"]).join(
            rng.choice(parts) for _ in range(rng.randint(0, 6)))))
    for _ in range(200):
        lines = [rng.choice(["---", "---", " ---", "typ:: plan"])]
        for _ in range(rng.randint(0, 5)):
            lines.append(rng.choice(["tytuł: Remont łazienki", "tags: [projekt, dom]", "brulion: document",
                                     "autor:: [[Lem]]", "  brulion: x", "# c", "żółw", "data: 2026-10-14",
                                     "liczba: 3.5", "n: 7", "lista:", "  - a", "  - \"b\"", "gotowe: true",
                                     "puste:", "aliases: [A, B]", "brulion: outline # r", ""]))
        lines.append(rng.choice(["---", "...", "", "x"]))
        out.append(("fm", rng.choice(["\n", "\r\n"]).join(lines)))
    url = "https://example.com/kot.jpg"
    for _ in range(120):
        body = " ".join(rng.choice([f"![k]({url})", f"![[{url}|Mój kot]]", f"![[{url}]]", f"[a]({url})",
                                    f"`![a]({url})`", f"![k]({url} \"t {url}\")", f"![k](<{url}>)",
                                    f"![![]({url})]({url})", "![a](https://example.com/pies.jpg)", "żółw 😀",
                                    "![a](https://example.com/a\\_b.png)", "\r\n"]) for _ in range(rng.randint(1, 5)))
        out.append(("retarget", F.join([body, rng.choice([url, "https://example.com/a_b.png", ""]),
                                        rng.choice(["assets/kot.jpg", "assets/Mój kot (2).jpg", "assets/100% #1.jpg",
                                                    "a<b>.png", ""])])))
    slash = ["", "przyp", "naglowek", "Nagłówek 2", "remind", "tab", "zad", "aufg", "überschrift", "uberschrift 2",
             "ZAŁĄCZNIK", "zalacznik", "  rys  ", "-on", "on", "x", "xyzzy", "ż", "/", "kod", "dok", "a"]
    for _ in range(120):
        out.append(("slash", rng.choice(slash) if rng.random() < 0.7 else line_text()))
    for _ in range(60):
        out.append(("cell", "".join(rng.choice(["a", "<br>", "<BR/>", "<br />", "<br\t/>", "<br  >", "<b>", "ż",
                                                "<bR\n>", " "]) for _ in range(rng.randint(0, 6)))))
    for _ in range(200):
        pieces = ["a", "ż", "ą", "ć", "\n", "- ", "zdania", " ", "aa", "x"]
        before = "".join(rng.choice(pieces) for _ in range(rng.randint(0, 8)))
        after = "".join(rng.choice(pieces) for _ in range(rng.randint(0, 8)))
        out.append(("delta", before + F + after))
    return out


def main():
    oracle, home = sys.argv[1], sys.argv[2]
    env = {"TZ": "UTC", "HOME": home, "XDG_CONFIG_HOME": os.path.join(home, "c"),
           "XDG_DATA_HOME": os.path.join(home, "d"), "XDG_CACHE_HOME": os.path.join(home, "k"),
           "XDG_RUNTIME_DIR": os.path.join(home, "r"), "PATH": os.environ.get("PATH", "")}
    for k in ("c", "d", "k", "r"):
        os.makedirs(os.path.join(home, k), exist_ok=True)
    items = inputs()
    stdin = "".join(f"{mode} {text.encode('utf-8').hex()}\n" for mode, text in items)
    answers = subprocess.run([oracle], input=stdin.encode(), env=env, capture_output=True, check=True).stdout
    answers = answers.decode().split("\n")[:-1]
    assert len(answers) == len(items), (len(answers), len(items))
    with gzip.open(OUT, "wt", encoding="ascii", compresslevel=9) as out:
        for (mode, text), answer in zip(items, answers):
            out.write(f"{mode}\t{text.encode('utf-8').hex()}\t{answer}\n")
    print(f"{len(items)} inputs → {OUT}")


if __name__ == "__main__":
    main()
