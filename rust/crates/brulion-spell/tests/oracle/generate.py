#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: inputs of the spell module and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNNN.txt`).

The corpus (seeded): lines of Markdown made of prose in Polish, English and other scripts, words
with apostrophes, hyphens, soft hyphens, digits, capitals, combining marks and letters above
U+FFFF, and every kind of syntax the scanner skips — code, comments, formulas, links, URLs,
tags, tokens, block ids, HTML, macros, footnotes, list and quote markers, task keywords,
properties, callouts — and mutations of them (the words, their dots, what a backend is asked,
the word at every position); words checked and corrected against word lists with personal and
ignored words; edit distances; language settings; dictionary encodings both ways.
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
R = "\x1e"

PROSE = ["Zażółć", "gęślą", "jaźń", "kot", "Kot", "KOT", "pies", "biało-czerwony", "biało\u2010czerwony", "don't",
         "O’Brien", "rock’n’roll", "donʼt", "dłu\u00adgie", "zaz\u0307o\u0301łc\u0301", "𝒜𝒷𝒸", "iPhone", "QtQuick",
         "NASA", "PDF-y", "mp3", "COVID-19", "snake_case", "notatka.md", "e.g.", "np.", "Koniec.", "a", "i",
         "jan@example.com", "@janek", "src/core", "C:\\Users", "\\alpha", "3.14", "10x", "ŹRÓDŁO", "Źródło",
         "Kraków", "ǅungla", "ǄUNGLA", "İstanbul", "straße", "Ⅻ", "x²", "٣ab", "Ωmega", "αβγ", "Привет", "日本語",
         "한국어", "मराठी", "-przed", "po-", "'cytat'", "‘inny’", "kot😀pies", "🐈", "tak", "–", "—", "…", "„słowo”",
         "(nawias)", "myślnik!", "kot,", "pies;", "-", "'", "’", "_też_", "**gruby**", "*pochyły*", "~~x~~", "==z==",
         "abc'", "'abc", "a-b-c-d", "x.y", "a@b", "ab_", "_ab", "aB", "Ab", "AB", "ABc", "ǈ", "ǈa", "Ǉa", "\u00a0",
         "Ŀ", "ŉ", "ﬁ", "ﬆ", "Ⓐbc", "ⓐbc", "ʰab", "abʰ"]
SYNTAX = ["`printf wartośc`", "``kod ` w``", "`otwarty", "%%ukryte słowa%%", "<!-- uwaga autora -->",
          "$\\frac{abc}{xyz}$", "$$sin cos$$", "$5", "[[Projekty/Dom|dom]]", "![[Szkic.excalidraw]]", "((abc-def))",
          "[strona główna](https://example.com/strona)", "[opis](<Moje notatki/plik.md>)",
          "![zdjęcie kota](assets/kot.png)", "https://www.przykład.pl/ścieżka?q=słowo#kotwica",
          "<https://example.com/abc>", "www.przyklad.pl", "[[niedomknięty", "#praca", "#[[Jan Kowalski]]",
          "#Remont/Łazienka", "C#", "📅 2026-10-15", "⏰ 2026-10-14 09:00", "🔁 co tydzień w poniedziałek", "⏫",
          "✅ 2026-10-01", "[#A]", "SCHEDULED: <2026-10-15 Thu>", "<2026-10-15 Thu 10:00>", "^abc123",
          "<span class=\"duże\">", "</span>", "&nbsp;", "&amp;", "&#123;", "&#x1F600;", "{{embed [[strona]]}}",
          "{{query (todo now)}}", "[^uwaga]", "<br>", "<b>tekst</b>", "<1 2>", "[x]", "[!note]", "{{", "}}"]
LEADS = ["", "", "", "- ", "* ", "+ ", "1. ", "12) ", "> ", "> - ", "- [ ] ", "- [x] ", "TODO ", "- DONE ",
         "DOING x ", "status:: ", "tags:: ", "> [!warning] ", "> [!tip]+ ", "  - ", "\t", "LATER", "NOW\n",
         "IN-PROGRESS ", "CANCELLED  ", "TODOs ", "[!x] "]


def line():
    parts = []
    for _ in range(rng.randint(0, 9)):
        parts.append(rng.choice(PROSE) if rng.random() < 0.7 else rng.choice(SYNTAX))
    text = rng.choice(LEADS) + rng.choice([" ", " ", "  ", "\t", "\n"]).join(parts)
    if rng.random() < 0.2 and text:
        i = rng.randrange(len(text) + 1)
        text = text[:i] + rng.choice([".", "-", "'", "/", "@", "_", "1", "`", "$", "[", "]", "#", "\n", "ż", "😀",
                                      "\u0301", "\u00ad"]) + text[i:]
    return text


POLISH = ["kot", "pies", "zażółć", "gęślą", "jaźń", "biało", "czerwony", "np.", "Kraków", "spotkanie", "z", "kotek",
          "kotka", "koty", "żuk", "ǆungla", "straße", "İstanbul", "x"]
ENGLISH = ["cat", "dog", "don't", "team", "meeting", "e.g.", "flag", "ship", "O'Brien", "NASA", "iPhone"]
WORDS = ["zażółć", "meeting", "zażułć", "Kot", "KOT", "kraków", "KRAKÓW", "zaz\u0307o\u0301łc\u0301", "don’t",
         "biało-czerwony", "flag-kot", "biało-czrwony", "PDF-y", "np.", "e.g.", "kot.", "np", "Brulion", "BRULION",
         "brulion", "Smartfonik", "z\u0307uk", "żuk", "blablabla", "kot-blabla", "", ".", "kat", "Kat", "pise",
         "qqqqqqqq", "kat.", "ǅungla", "ǄUNGLA", "ǆUNGLA", "STRASSE", "Straße", "ISTANBUL", "İSTANBUL", "istanbul",
         "X", "-", "--", "kot--pies", "obrien", "O’BRIEN", "Nasa", "IPHONE", "𝒜𝒷𝒸", "Ⓐ", "kotek.", "kotka-koty",
         "kot-", "-kot", "co.", "...", "a.b.", "Żuk", "ŻUK"]


def corpus():
    items = []
    for _ in range(2500):
        items.append(("words", F.join([line(), rng.choice(["1", "1", "0"])])))
    for _ in range(300):
        items.append(("norm", rng.choice(PROSE + WORDS) + rng.choice(["", "-", "\u2011x", "\u00ad", "’s"])))
    for _ in range(600):
        words = rng.sample(WORDS, rng.randint(1, 6))
        personal = rng.sample(["Brulion", "smartfonik", "  żuk ", "\u017cuk", "y", "kot", "ǅ", "STRASSE", "x²"],
                              rng.randint(0, 2))
        ignored = rng.sample(["blablabla", "blabla", "y", "Ⓐ", "kat"], rng.randint(0, 2))
        polish = R.join(POLISH) if rng.random() < 0.8 else ""
        english = R.join(ENGLISH) if rng.random() < 0.8 else ""
        items.append(("check", F.join([R.join(words), R.join(personal), R.join(ignored), polish, english,
                                       str(rng.choice([6, 1, 2, 0, 10]))])))
    for _ in range(300):
        a = rng.choice(WORDS + POLISH + ENGLISH)
        b = rng.choice(WORDS + POLISH + ENGLISH)
        items.append(("edit", F.join([a.lower(), b.lower(), str(rng.choice([0, 1, 2, 3, 5]))])))
    names = ["pl_PL", "en_US", "en-GB", "en_GB-ise", "PL", "csb_PL", "pl_PL.UTF-8", "C", "", "polski", " de_DE",
             "pl@euro", "pl\n", "pt_BR", "x", "zh-Hant", "en_", "e", "fra", "fran", "pl.", "ąę", "auto"]
    for _ in range(300):
        setting = rng.choice(["auto", "", "pl", "en", "pl,en", " EN , pl ", "pl,de", "pl,pl_PL,pl", ",,,!!", "de",
                              "en_GB, pl_PL", "AUTO", "pl;en", "ąę,pl", "csb,pl"])
        items.append(("lang", F.join([setting, rng.choice(names), rng.choice(names),
                                      R.join(rng.sample(names, rng.randint(0, 5)))])))
    encodings = ["ISO8859-2", "iso-8859_2", "ISO8859-1", "ISO8859-15", "UTF-8", "utf8", "KOI8-R", "", "latin2",
                 "LATIN9", "Latin-1", "ISO 8859 2", "ISO-8859-16"]
    texts = ["zażółć gęślą jaźń ŻÓŁĆ ĘŚĄŹŃ", "café", "€Š", "żółw", "don't", "voilà", "¤", "😀", "kot", "", "ß",
             "Œuvre", "\u00a0", "\x7f\x80", "Ÿ", "ő", "˘"]
    for _ in range(300):
        items.append(("enc", F.join([rng.choice(encodings), rng.choice(texts)])))
    for _ in range(300):
        items.append(("dec", F.join([rng.choice(encodings),
                                     bytes(rng.randrange(256) for _ in range(rng.randint(0, 12))).hex()])))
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
