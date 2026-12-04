#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: charts and what the C++ chart module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNNN.txt`).

The corpus (seeded): ```chart blocks of every key in Polish, English and without diacritics,
comments, quotes and brackets, garbage lines and mutations; pages of tables (Polish numbers,
currencies, percents, formulas, summary rows, Markdown in cells, emoji, long labels, gaps,
hostile numbers) and calc blocks above and below the chart; query results with gaps and
infinities; laid out at widths from 1 to 5000 and infinite, in three locales and font sizes —
the spec, the data, the description at several bounds, every item of the scene to the last bit
and its SVG.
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

LABELS = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Żółć", "**Płytki** z Castorama", "Klej *elastyczny*",
          "[[Fuga szara]] #zakupy", "`Silikon` i [taśma](https://example.com/tasma)", "Listwy<br>__przypodłogowe__",
          "Listwy<BR />x", "a<br\t/>b", "<b>x</b>", "🍕 Jedzenie", "🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕🦕", "Razem", "Suma", "",
          "ſ", "ŁÓDŹ", "x" * 60, "Wiersz z długą etykietą " * 4, "ż" * 230, "==mark==", "a  \t b", "|", "\\|", "WWWWWWWW",
          "iiiiiiii", "=40+5", "=B2*2", "2026-11-15", "#tag", "́a", "a​b", "中文标签", "𠀀𠀁𠀂"]
NUMBERS = ["1 200 zł", "1 500 zł", "900", "950", "1,5", "1.5", "-3", "12%", "1e3", "0", "-0", "nan", "inf", "dużo", "",
           "=B2-300", "=sum(above)", "=[Godziny]*stawka", "=1/0", "1e300", "999999999999999", "1e16", "3", "7", "42",
           "100", "0,001", "-1 000", "$5", "5 €", "1 000 000", "2.5k", "=A1", "=C2+1", "==", " 4 ", "**5**", "`6`",
           "1 000", "-12,5%", "0.0001", "123456.789", "=avg(above)", "=max(B2:B4)"]
HEADERS = ["Miesiąc", "Przychód", "Koszt", "Uwagi", "**Pozycja**", "Cena *netto*", "`Ilość`", "a", "b", "Godziny",
           "Kwota", "Dzień", "Wynik", "k1", "", "Zysk", "ŻÓŁW", "Year", "Value"]
SPEC_LINES = ["type: bar", "type: line", "type: pie", "typ: kołowy", "Typ: Słupkowy", "rodzaj: liniowy",
              "type: radar", "type:", "TYPE: PIE", "type: kolo", "table: above", "table: 1", "table: 2", "table: 3",
              "tabela: powyżej", "table: 0", "table: -1", "table: 100001", "table: ostatnia", "table: +2", "table: 2 ",
              "calc: above", "calc: 1", "obliczenia: 2", "query: type:tasks group:status", "query:", "zapytanie: x",
              "x: Miesiąc", "x: miesiac", "x: D", "x: A", "x: Rok", "x: \"Cena netto\"", "x: [Uwagi]", "x: „Koszt”",
              "etykiety: Pozycja", "y: Przychód, Koszt", "y: KOSZT", "y: B, C", "y: C, B", "y: Koszt, koszt",
              "y: Uwagi", "y: \"Koszt, brutto\"; [Zysk]", "y: „Przychód\" ; Koszt", "y: \"niedomknięte, x",
              "wartości: Godziny", "values: Kwota", "y: b", "y: k1, k2, k3", "y:", "title: Budżet 2026",
              "tytuł: Żółć & <b>", "title: http://example.com", "title: " + "T" * 250, "title: 🦕" * 3,
              "// komentarz", "# komentarz", "%% x %%", "", "   ", "hello", ": bar", "colour: red",
              "type: line   // linie", "title: a // b", "title: a//b", "\ttype:\tpie"]


def table(rows=None, cols=None):
    cols = cols or rng.randint(1, 5)
    rows = rows if rows is not None else rng.randint(0, 9)
    head = [rng.choice(HEADERS) for _ in range(cols)]
    out = "| " + " | ".join(head) + " |\n|" + "|".join(rng.choice(["---", "--:", ":-:", ":--"]) for _ in head) + "|\n"
    for r in range(rows):
        cells = [rng.choice(LABELS) if c == 0 and rng.random() < 0.8 else rng.choice(NUMBERS) for c in range(cols)]
        if rng.random() < 0.1:
            cells = cells[: rng.randint(0, cols)]
        out += "| " + " | ".join(cells) + " |\n"
    if rng.random() < 0.3:
        out += "| Razem | " + " | ".join("=sum(above)" for _ in range(cols - 1)) + " |\n"
    return out + "\n"


CALC_LINES = ["czynsz = 1800", "Jedzenie: 1 200", "300 + 50   // inne", "", "suma", "błąd = 1/0", "tekst = \"abc\"",
              "stawka = 100", "x = stawka * 2", "# wydatki", "razem", "średnia", "avg", "2 + 2 # cztery", "a = 1e300 * 1e10",
              "Kawa: 12 zł", "10%", "1 000 000", "dużo", "y = x / 0", "🍕: 30"]


def calc_block():
    return "```calc\n" + "\n".join(rng.choice(CALC_LINES) for _ in range(rng.randint(0, 8))) + "\n```\n\n"


BAD = {"type: radar", "type:", "table: 0", "table: -1", "table: 100001", "table: ostatnia", "query:", "x: Rok",
       "hello", ": bar", "colour: red", "zapytanie: x", "query: type:tasks group:status", "calc: above", "calc: 1",
       "obliczenia: 2", "table: 3", "table: 2"}
GOOD = [line for line in SPEC_LINES if line not in BAD]


def spec(good=False):
    pool = GOOD if good else SPEC_LINES
    lines = [rng.choice(pool) if rng.random() < 0.95 else rng.choice(SPEC_LINES) for _ in range(rng.randint(0, 4))]
    if good and rng.random() < 0.3:
        lines.append(rng.choice(["calc: above", "calc: 1", "table: 2"]))
    text = "\n".join(lines)
    if rng.random() < 0.1 and text:
        i = rng.randrange(len(text))
        text = text[:i] + rng.choice([":", "\n", "/", "ż", "\"", "["]) + text[i:]
    if rng.random() < 0.05:
        text = text.replace("\n", "\r\n")
    return text


def layout_fields():
    return [rng.choice(["640", "1", "150", "200", "320", "439", "440", "441", "800", "1000", "5000", "inf", "-inf",
                        "nan", "250.5"]),
            rng.choice(["0", "0", "1", "2"]),
            rng.choice(["13", "13", "9.5", "0", "-1", "200", "201", "nan", "17"]),
            rng.choice(["2000", "2000", "500", "60", "1", "0", "35", "120"])]


def corpus():
    items = []
    for _ in range(1500):
        items.append(("spec", spec()))
    for _ in range(4000):
        parts = [table()] if rng.random() < 0.8 else []
        for _ in range(rng.randint(0, 2)):
            parts.append(rng.choice([table, table, calc_block, lambda: "Tekst akapitu.\n\n", lambda: "stawka:: 5\n\n"])())
        before = "".join(parts)
        after = "".join(rng.choice([table, calc_block])() for _ in range(rng.randint(0, 1)))
        chart = spec(good=rng.random() < 0.85)
        page = before + "```chart\n" + chart + "\n```\n" + after
        line = before.count("\n")
        items.append(("render", F.join([page, str(line), chart] + layout_fields())))
    # Big tables: at and beyond the bounds.
    for rows in (399, 400, 401):
        page = table(rows=rows, cols=2)
        items.append(("render", F.join([page + "```chart\n\n```\n", str(page.count("\n")), ""] + layout_fields())))
    for _ in range(400):
        groups = []
        for _ in range(rng.randint(0, 12)):
            groups.append(rng.choice(LABELS) + "=" + rng.choice(["3", "1", "0", "-2", "inf", "-inf", "nan", "1e16",
                                                                   "2.5", "1000000", "7"]))
        if rng.random() < 0.05:
            groups = ["g%d=1" % i for i in range(rng.choice([400, 401]))]
        error = rng.choice([""] * 8 + ["Nieznany klucz „x”", "%1 błąd"])
        chart = "query: type:tasks group:status\n" + rng.choice(["", "type: pie", "type: line", "title: Zadania"])
        items.append(("query", F.join([R.join(groups), error, chart] + layout_fields())))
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
