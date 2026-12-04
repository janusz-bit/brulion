#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: inputs of the query parser and the full-text index and what the
C++ index module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNNN.txt`).

The corpus (seeded): queries of every key, alias, operator and value (PL/EN), quotes „…” “…” «…»,
comments, brackets, property filters, views, columns and summaries, garbage and mutations of all
of them (parse, key tokens); notes with ```query blocks (fences, list items, tildes, CRLF,
unclosed quotes and fences) and the edits of their names (find, format, retarget); sessions of a
full-text index (documents set, replaced and removed, squeezes, searches with prefixes and typos,
the cache's encoding and decoding); hand-made and broken search sections (decode).
"""
import gzip
import hashlib
import os
import random
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt.gz")
rng = random.Random(20261204)
F, R, L = "\x1f", "\x1e", "\x1d"

KEYS = ["type", "typ", "status", "stan", "priority", "priorytet", "prio", "tag", "tags", "tagi", "page", "strona",
        "path", "ścieżka", "sciezka", "folder", "ref", "link", "links", "linki", "odnośnik", "text", "tekst", "due",
        "termin", "deadline", "scheduled", "zaplanowane", "plan", "start", "początek", "done", "zrobione",
        "wykonane", "created", "utworzone", "remind", "reminder", "przypomnienie", "date", "data", "dzień", "sort",
        "sortuj", "group", "grupuj", "limit", "is", "jest", "view", "widok", "columns", "column", "cols", "kolumny",
        "kolumna", "summary", "summaries", "podsumowanie", "podsumowania", "TYPE", "Status", "foo", "_x", "x-y",
        "Ść", "á", "𝐀b", "ž", "k1"]
VALUES = ["tasks", "zadania", "blocks", "bloki", "pages", "strony", "notatki", "reminders", "przypomnienia",
          "todo", "doing", "done", "cancelled", "canceled", "deferred", "waiting", "open", "otwarte", "closed",
          "zamknięte", "all", "any", "wszystkie", "do zrobienia", "w-toku", "w_toku", "highest", "high", "wysoki",
          "średni", "medium", "low", "niski", "lowest", "none", "normal", "brak", "blocked", "zablokowane",
          "blocking", "running", "w pomiarze", "tracked", "z-czasem", "today", "tomorrow", "jutro", "wczoraj",
          "+7d", "-2w", "this-week", "next-month", "overdue", "2026-10-15", "2026-13-45", "today..+7d", "..",
          "someday", "nigdy", "<=+7d", ">today", ">=-2w", "<overdue", "=this-week", "<", "<=", "page", "-priority",
          "+due", "due::", "status::", "koszt", "-koszt", "title", "tytuł", "path", "size", "list", "lista",
          "table", "tabela", "board", "kanban", "gallery", "karty", "calendar", "kalendarz", "mapa", "20", "0",
          "10000", "10001", "-5", "dużo", "99999999999999999999", "007", "praca", "#praca", "#Praca", "[[Dom Jana]]",
          "[[ Dom ]]", "[[]]", "\"Lista zakupów\"", "„Plan”", "“Inny”", "«Kot»", "\"\"", "\"a,b\"", "Projekty/",
          "Projekty/*", "*dom*", "this", "ta", "bieżąca", "Łódź", "ŻÓŁW", "x,y", ",", ",,", "a,,b", "koszt=suma",
          "Brutto=średnia", "koszt=suma2", "\"Brutto = koszt * 1.23\"", "\" = koszt\"", "\"Koszt (zł) = koszt\"",
          "tytuł,status,Budżet", "koszt=sum,Brutto=avg", "", "::", "//x", "https://e.pl", "[[a", "]]", "\"bez",
          "𝐀", "🦕", "áb"]
PROP_KEYS = ["status", "koszt", "Budżet", "termin-oddania", "\"Termin oddania\"", "właściciel", "ocena", "a",
             "\"\"", "x_y", "-k", "k-", "Ść", "𝐀"]
PROP_VALUES = ["done", "\"w toku\"", "„w toku”", ">100", "<=1200", "\">= 5\"", "100..200", "today..+7d", "none",
               "brak", "dowolna", "any", "*dom*", "[[Jan Kowalski]]", ">=100", "=99.5", "[[a]]..[[b]]", "100..",
               "..5", "<none", ">", "", "[[", "]]", "\"", "„x", "<<<5", "*", "9999999999999999999999999",
               "-1e400", "2026-13-45", "b::c", "\"none\"", "planowany", ",", "a,b", ">1000"]
WORDS = ["kawa", "mleko", "Zażółć", "gęślą", "jaźń", "kupić", "\"dwa słowa\"", "„dokładna fraza”", "“inna”",
         "«kot»", "[[Jan Kowalski]]", "[[bez końca", "#praca", "#", "# ", "-", "-kupić", "10:30", "::::",
         "https://example.com/a", "//", "// komentarz", "#Dom/kuchnia", "-#prywatne", "-[[Stare]]", "[[A, B]]",
         "🦕", "ſ", "K", "ŁÓDŹ", "x́"]
SEPS = [" ", " ", " ", "  ", "\t", "\n", "\r\n", "\r", " \n# ", "\n// x\n", "\n# Moje zadania: x\n"]

QUERY_ROWS = [
    "type:tasks status:todo,doing tag:praca due:<=+7d sort:due limit:20", "status:open", "sort:priority",
    "group:status", "remind:today", "tag:praca \"lista zakupów\"", "type:pages tag:projekt sort:page group:tag",
    "// moje zadania\ntype:tasks\nstatus:open // otwarte\n", "typ:zadania stan:otwarte termin:jutro priorytet:wysoki",
    "ścieżka:Projekty/ STATUS:Zrobione", "#praca [[Jan Kowalski]]", "-tag:praca -kupić -\"dwa słowa\"",
    "„dokładna fraza” “inna fraza”", "https://example.com/a", "10:30", "- kawa", "", "due:today..+7d",
    "due:overdue scheduled:none start:any", "done:=this-week", "[[bez końca", "\"\" „”", "::::", "#",
    "# Moje zadania: otwarte\nstatus:open", "  #\ttytuł: x\r\n#praca", "# a: b\rtag:praca", "kawa # mleko",
    " \t\n ", "// nic", "// nic: x\rstatus:open", "ścieżka:x",
    "type:tasks status:open,deferred -tag:#Praca,[[Dom Jana]] due:<=+7d,none priority:high,brak sort:due,-priority "
    "group:page limit:20 \"a b\"", "due:<2026-10-15 due:>today due:>=-2w scheduled:<=tomorrow",
    "ref:[[Jan Kowalski]],\"Dom Jana\" page:this path:\"Moje notatki/\"", "foo:bar", "status:", "tag:#",
    "status:maybe", "priority:urgent", "type:files", "type:tasks,pages", "due:someday", "due:today,nigdy", "due:<=",
    "due:<overdue", "limit:0", "limit:dużo", "limit:10001", "limit:-5", "\"bez końca", "„bez końca", "-sort:due",
    "-limit:5", "type:pages status:todo", "type:pages remind:today", "type:tasks typ:bloki", "group:page group:tag",
    "tag:\"\"", "_x:1", "status:,", "status::done", "status::\"w toku\"", "status::„w toku”", "koszt::>100",
    "koszt::<=1200", "koszt::\">= 5\"", "koszt::100..200", "termin::today..+7d", "termin::none", "termin::brak",
    "ocena::dowolna", "-status::zrobione", "nazwa::*dom*", "właściciel::[[Jan Kowalski]]", "Budżet::>=100",
    "\"Termin oddania\"::2026-11-01", "termin-oddania::any", "status::\"none\"", "koszt::=99.5",
    "status::\"w toku\",planowany koszt::<100,>1000", "status::", "koszt::>", "termin::<none", "koszt::100..",
    "koszt::..5", "view:mapa", "view:table widok:tablica", "-view:table", "columns:\" = koszt\"",
    "columns:\"Brutto =\"", "summary:koszt=suma2", "summary:koszt", "group:status group:etap", "\"termin::5",
    "type:pages view:tabela kolumny:tytuł,status,Budżet,\"Brutto = koszt * 1.23\",\"Koszt (zł) = koszt\",due "
    "summary:koszt=suma,Brutto=średnia sort:-koszt group:status", "view:board group:status sort:due,priorytet::",
    "type:tasks group:status::", "sort:size,-ocena", "widok:kalendarz", "view:galeria", "a::[[", "a::]]", "a::\"",
    "a::„x", "a::<<<5", "a::..", "a::*", "a::[[x]]..", "::x", "a:: ", "a::,,,", "a::>=[[x]]",
    "a::9999999999999999999999999", "a::-1e400", "a::2026-13-45", "\"\"::x", "a::b::c", "page:Łódź",
    "-strona:\"Żółta łódź\" status:open", "page:this", "ref:[[Zażółć gęślą jaźń]]", "tag:praca linki:[[Ćma]] sort:due",
    "path:Projekty/ status:todo", "due:<today \"źdźbło\" group:page", "type:pages group:etap", "type:pages sort:koszt",
]


def token():
    r = rng.random()
    if r < 0.45:
        neg = "-" if rng.random() < 0.15 else ""
        vals = [rng.choice(VALUES) for _ in range(rng.choice([1, 1, 1, 2, 3]))]
        return neg + rng.choice(KEYS) + ":" + ",".join(vals)
    if r < 0.65:
        neg = "-" if rng.random() < 0.15 else ""
        vals = [rng.choice(PROP_VALUES) for _ in range(rng.choice([1, 1, 2]))]
        return neg + rng.choice(PROP_KEYS) + "::" + ",".join(vals)
    return rng.choice(WORDS)


def query():
    out = ""
    for _ in range(rng.randint(0, 7)):
        out += token() + rng.choice(SEPS)
    return out


def mutate(s):
    s = list(s)
    for _ in range(rng.randint(1, 4)):
        r = rng.random()
        if s and r < 0.4:
            del s[rng.randrange(len(s))]
        elif r < 0.8:
            s.insert(rng.randint(0, len(s)), rng.choice(":,\"„”[]#-<>=. \n*/\\ąż🦕́"))
        elif s:
            i = rng.randrange(len(s))
            s[i] = rng.choice("abc:\"[]")
    return "".join(s)


QBODY = ["type:tasks tag:praca ref:Dom page:Zakupy path:Projekty/ status:open",
         "#dom -#prywatne [[Jan Kowalski]] -[[Stare]] -tag:x",
         "tagi:ogród Strona:Łąka ŚCIEŻKA:Działka/ odnośnik:[[Żółw]] folder:a/ linki:b",
         "tag:praca,#dom,[[Mój tag]] page:\"Lista zakupów\",„Plan”,Inne ref:[[A, B]],C",
         "# tag:komentarz\nref:Dom // tag:też-komentarz\n\"tag:fraza\" słowo ref://adres tag:",
         "tag:przed \"bez końca ref:po", "ref:[[ Dom ]] tag:[[ x ]]", "tag: ref:[[]] page:\"\"",
         "type:pages projekt::[[Projekty/Dom]],[[Ogród]] -szef::=[[Jan]]", "status::done koszt::[[a]]..[[b]]",
         "page:«Kot» ref:“Inny” tag:#[[Mój tag]]", "path:\"Moje notatki/\" -path:Archiwum/*"]
NAME_VALUES = ["Mieszkanie", "Mój dom", "A, B", "Dom „Pod lasem”", "//x", "a\"b", "a]]b", "a\nb", " ", "",
               "Projekty/Mój dom", "Łódź", "x»y", "[[x", "🦕", "Archiwum/Dom"]


def note():
    parts = []
    for _ in range(rng.randint(1, 4)):
        body = "\n".join(rng.choice(QBODY + [query()]) for _ in range(rng.randint(1, 3)))
        r = rng.random()
        if r < 0.4:
            parts.append(f"```query\n{body}\n```")
        elif r < 0.5:
            parts.append(f"~~~query\n{body}\n~~~")
        elif r < 0.6:
            parts.append(f"```Query\n{body}\n```")
        elif r < 0.75:
            ind = rng.choice(["  ", "\t", "   "])
            parts.append(f"- ```query\n" + "\n".join(ind + ln for ln in body.split("\n")) + f"\n{ind}```")
        elif r < 0.8:
            parts.append(f"1. ```query\n   {body}\n   ```")
        elif r < 0.85:
            parts.append(f"```query\n{body}")  # unclosed
        elif r < 0.9:
            parts.append(f"```js\n{body}\n```")
        else:
            parts.append(rng.choice(["- notatka #tag [[Link]]", "Wstęp", "- query tag:x", "``query\ntag:a\n``",
                                     "> ```query\n> tag:cytat\n> ```", "---\ntags: [a]\n---"]))
    text = "\n\n".join(parts) + rng.choice(["", "\n"])
    if rng.random() < 0.2:
        text = text.replace("\n", "\r\n")
    if rng.random() < 0.1:
        text = "﻿" + text
    return text


DOC_WORDS = ["żółw", "zolw", "żółwia", "żółwie", "Żółć", "spotkanie", "spot", "spotkanei", "łódź", "lodz", "raport",
             "raportowanie", "rapotr", "rampa", "kawa", "kara", "mleko", "mleka", "ogród", "źdźbło", "zdzblo", "gęś",
             "jaźń", "zebranie", "zakupowy", "zakopawy", "kot", "kit", "2026", "10", "🦕", "x" * 70, "ſ", "K",
             "á", "𝐀𝐁𝐂𝐃", "ǅ", "İstanbul", "日本語", "ﬃ", "Ꭰ", "ꭰ", "\U00020000", ""]
IDS = ["a.md", "b.md", "Notatki/Żółw.md", "Ć.md", "z.md", "🦕.md", ".md", "\U00010000.md", "A.md", "aa.md"]


def text(n):
    return " ".join(rng.choice(DOC_WORDS) for _ in range(n))


def search_session():
    records = []
    for _ in range(rng.randint(1, 25)):
        r = rng.random()
        if r < 0.55:
            aliases = L.join(text(rng.randint(1, 2)) for _ in range(rng.randint(0, 2)))
            content = text(rng.randint(0, 30))
            if rng.random() < 0.05:
                content += " %%🔐β RlnsQriAmH0U5/O9fiS5eb6h7YXZQH+S7KOYIBsuyi6wYRW4tDzgVE1hpbf9gvcLbUrqDLf5BRwiOy== 🔐%%"
            records.append(F.join(["S", rng.choice(IDS), text(rng.randint(0, 3)), aliases, content]))
        elif r < 0.65:
            records.append(F.join(["X", rng.choice(IDS)]))
        elif r < 0.68:
            records.append("Z")
        elif r < 0.88:
            q = text(rng.randint(1, 3))
            if rng.random() < 0.3:
                q = q[: rng.randint(1, max(1, len(q)))]
            records.append(F.join(["Q", q, str(rng.choice([1, 3, 10, 100]))]))
        elif r < 0.93:
            records.append("E")
        elif r < 0.96:
            records.append("D")
        else:
            records.append(F.join(["T", text(rng.randint(0, 5))]))
    records.append("E")
    return R.join(records)


def varint(v):
    out = bytearray()
    while v >= 0x80:
        out.append((v & 0x7F) | 0x80)
        v >>= 7
    out.append(v)
    return bytes(out)


def sstr(s, utf16=False):
    if utf16:
        b = s.encode("utf-16-le", "surrogatepass")
        return varint(((len(b) << 1) | 1) + 1) + b
    b = s.encode()
    return varint((len(b) << 1) + 1) + b


def section():
    docs = rng.sample(IDS, rng.randint(1, 4))
    out = varint(len(docs))
    for d in docs:
        out += sstr(d, rng.random() < 0.1) + struct.pack("<Q", rng.getrandbits(64))
        for _ in range(3):
            out += varint(rng.choice([0, 1, 5, 40, 2097152, 2**32 - 1]))
    terms = sorted(set(rng.sample(DOC_WORDS[:30], rng.randint(0, 6))), key=lambda t: t.encode("utf-16-be"))
    out += varint(len(terms))
    for t in terms:
        out += sstr(t, rng.random() < 0.05)
        chosen = sorted(rng.sample(range(len(docs)), rng.randint(1, len(docs))))
        out += varint(len(chosen))
        prev = -1
        for c in chosen:
            out += varint(c - prev)
            prev = c
            for _ in range(3):
                out += varint(rng.choice([0, 1, 3, 31, 32, 2097151, 2097152]))
    if rng.random() < 0.1:
        out += sstr("\ud800x", True)  # a lone surrogate in a term (UTF-16 form)
    return out


def mutate_bytes(b):
    b = bytearray(b)
    for _ in range(rng.randint(1, 3)):
        r = rng.random()
        if b and r < 0.4:
            b[rng.randrange(len(b))] = rng.randrange(256)
        elif b and r < 0.7:
            del b[rng.randrange(len(b)):]
        else:
            b.insert(rng.randint(0, len(b)), rng.randrange(256))
    return bytes(b)


def corpus():
    items = []

    def add(mode, inp):
        items.append((mode, inp.encode("utf-8", "surrogatepass")))

    for q in QUERY_ROWS:
        add("parse", q)
        add("keys", q)
        for _ in range(4):
            add("parse", mutate(q))
    for _ in range(12000):
        q = query()
        add("parse", q)
        if rng.random() < 0.3:
            add("parse", mutate(q))
        if rng.random() < 0.15:
            add("keys", q)
    for k in KEYS + PROP_KEYS + ["Termin Oddania", "budżet_roczny::", "Średnia", "najpóźniej", "bogus", "suma"]:
        add("keys", k)
    add("parse", query() * 200)  # a long query
    add("parse", "a" * 20000 + ":" + "b," * 5000)
    for _ in range(3000):
        content = note()
        values = L.join(rng.choice(NAME_VALUES) for _ in range(rng.randint(0, 3)))
        add("names", content + F + values)
        if rng.random() < 0.2:
            add("names", mutate(content) + F + values)
    for _ in range(700):
        add("search", search_session())
    for _ in range(600):
        s = section()
        add("decode", s.hex())
        add("decode", mutate_bytes(s).hex())
    for _ in range(50):
        add("decode", bytes(rng.randrange(256) for _ in range(rng.randint(0, 40))).hex())
    return items


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    items = corpus()
    data = "".join(f"{mode} {inp.hex()}\n" for mode, inp in items).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(items), (len(lines), len(items))
    if dump:
        os.makedirs(dump, exist_ok=True)
    with gzip.open(OUT, "wt", encoding="ascii", compresslevel=9) as f:
        for i, ((mode, inp), answer) in enumerate(zip(items, lines)):
            raw = bytes.fromhex(answer)
            f.write(f"{mode}\t{inp.hex()}\t{hashlib.sha256(raw).hexdigest()}\n")
            if dump:
                with open(os.path.join(dump, f"{i:05}.txt"), "wb") as d:
                    d.write(raw)
    print(len(items), "inputs")


if __name__ == "__main__":
    main()
