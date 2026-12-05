#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: sessions of the views module and what the C++ answered.

    python3 -I tests/oracle/generate.py <the built oracle> [<sessions> [<first seed> [<output>]]]

The oracle is `oracle.cpp` here (built by build.sh), run with TZ=Europe/Warsaw. A session is a
generated notebook (N records) and what is asked of it: query views (V) and bases (B) with the
edits of what they show (moves, days, new pages and tasks), `.base` write-backs (W), summaries
(S), row edits (E), query-text options (O) and query lists (L) — generated over the notebook's own
names, some mutated (characters dropped, doubled, swapped). Each fixture line: the session as hex,
a tab, the oracle's answer as hex.
"""
import gzip
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt.gz")
F = "\x1f"
R = "\x1e"
I = "\x1d"
J = "\x1c"

FOLDERS = ["", "Projekty", "Projekty/Archiwum", "Ludzie", "Książki", "journals", "Notatki/Żółw", "x-szkic"]
NAMES = ["Dom", "Ogród", "Garaż", "Jan Kowalski", "Żaneta", "Lalka", "Quo vadis", "Budżet", "Łódź", "Plan 2026",
         "Spotkanie", "Remont", "🦕 Dino", "Kawa", "Káwa", "Raport", "C#", "x plik"]
KEYS = ["status", "koszt", "Budżet", "termin", "właściciel", "etykiety", "pilne", "autor", "cena", "ocena",
        "Data zakupu", "etap", "postęp", "priorytet", "rola", "data", "due", "obiekt", "image", "okladka", "banner"]
STATUSES = ["w toku", "planowany", "zrobione", "wstrzymany", "Zrobione", "żółw", ""]
WORDS = ["w toku", "planowany", "zrobione", "Zażółć gęślą jaźń", "żółw", "ŻÓŁW", "Łódź", "kawa", "dom", "x",
         "remont łazienki", "a,b,c", "🦕", "Káwa", "", "  spacje  ", "1,5", "tak", "true", "False", "#zakupy"]
DATES = ["2026-10-10", "2026-10-14", "2026-10-15", "2026-10-20", "2026-11-02", "2025-10-26", "2026-03-29",
         "2026-02-28", "2024-02-29", "2026-12-31", "2027-01-01", "2026-09-28", "2026-10-31"]
TIMES = ["09:30", "23:30", "00:00", "02:30", "12:00", "03:00"]
NOWS = ["2026-10-14T10:00:00", "2025-10-26T02:30:00", "2026-03-29T01:59:00", "2026-12-31T23:59:00", ""]
TAGS = ["projekt", "dom", "praca", "Praca", "zakupy", "klasyka/polska", "żółw", "🦕", "Projekt/Dom", "książka"]
PRIOS = ["⏫", "🔼", "🔽", "🔺", "⏬"]
SUMMARY_FNS = ["sum", "average", "median", "min", "max", "range", "stddev", "count", "empty", "filled", "unique",
               "checked", "unchecked", "earliest", "latest", "suma", "średnia", "najwcześniej", "bogus"]


class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed)
        self.paths = []
        self.contents = {}

    def pick(self, xs):
        return self.r.choice(xs)

    def chance(self, p):
        return self.r.random() < p

    def mutate(self, s):
        if not s or not self.chance(0.12):
            return s
        i = self.r.randrange(len(s))
        k = self.r.randrange(3)
        if k == 0:
            return s[:i] + s[i + 1:]
        if k == 1:
            return s[:i] + s[i] + s[i:]
        j = self.r.randrange(len(s))
        lst = list(s)
        lst[i], lst[j] = lst[j], lst[i]
        return "".join(lst)

    # ---- the notebook ------------------------------------------------------------------------------

    def scalar(self, key):
        k = self.r.randrange(10)
        if key in ("status", "etap", "rola"):
            return self.pick(STATUSES) or "x"
        if key in ("koszt", "Budżet", "cena", "ocena", "postęp"):
            return str(self.r.choice([0, 1, 7, 99.5, 250, 300, 1200, 5000, -5, 39.9, 1e21, 0.1, 12.25]))
        if key in ("termin", "data", "due", "Data zakupu"):
            return self.pick(DATES) + (" " + self.pick(TIMES) if self.chance(0.25) else "")
        if key in ("etykiety",):
            return "[" + ", ".join(self.pick(WORDS).replace(",", "").strip() or "a" for _ in range(self.r.randrange(4))) + "]"
        if key in ("właściciel", "autor"):
            return '"[[%s]]"' % self.pick(NAMES)
        if key == "pilne":
            return self.pick(["true", "false", "TRUE", "null"])
        if key in ("image", "okladka", "banner"):
            return self.pick(['"[[okładka.png]]"', '"![[góry.jpg]]"', "https://example.com/a.png", '"#ff8800"',
                              '"#abc"', '"[[Dom]]"'])
        if k == 0:
            return "[[%s]]" % self.pick(NAMES)
        return self.pick(WORDS) or "tekst"

    def note(self):
        lines = []
        keys = self.r.sample(KEYS, self.r.randrange(0, 7))
        if keys and self.chance(0.75):
            lines.append("---")
            for key in keys:
                if key == "obiekt":
                    lines.append("obiekt:\n  a: 1")
                else:
                    lines.append("%s: %s" % (key, self.scalar(key)))
            if self.chance(0.7):
                lines.append("tags: [" + ", ".join(self.r.sample(TAGS, self.r.randrange(1, 3))) + "]")
            lines.append("---")
        elif keys:
            for key in keys[:3]:
                if " " not in key:
                    lines.append("%s:: %s" % (key, self.scalar(key).strip('"')))
            if self.chance(0.5):
                lines.append("tags:: " + self.pick(TAGS))
            lines.append("")
        if self.chance(0.5):
            lines.append("# " + self.pick(NAMES))
        for _ in range(self.r.randrange(0, 7)):
            k = self.r.randrange(8)
            if k in (0, 1, 2):
                indent = "  " if self.chance(0.25) else ""
                mark = self.pick([" ", "x", "/", "-", " ", ">"])
                extra = ""
                if self.chance(0.6):
                    extra += " 📅 " + self.pick(DATES) + (" " + self.pick(TIMES) if self.chance(0.15) else "")
                if self.chance(0.2):
                    extra += " ⏳ " + self.pick(DATES)
                if self.chance(0.1):
                    extra += " 🛫 " + self.pick(DATES)
                if self.chance(0.3):
                    extra += " " + self.pick(PRIOS)
                if self.chance(0.2):
                    extra += " ✅ " + self.pick(DATES)
                if self.chance(0.1):
                    extra += " ➕ " + self.pick(DATES)
                if self.chance(0.3):
                    extra += " #" + self.pick(TAGS)
                lines.append("%s- [%s] %s%s" % (indent, mark, self.pick(WORDS) or "zadanie", extra))
                if self.chance(0.4):
                    lines.append("%s  %s:: %s" % (indent, self.pick(["etap", "koszt", "pilne", "data", "osoba"]),
                                                  self.pick(["zakupy", "montaż", "12", "true", "2026-10-21", "[[Dom]], [[Ogród]]", ""])))
            elif k == 3:
                lines.append("- Link do [[%s]] i #%s" % (self.pick(NAMES), self.pick(TAGS)))
            elif k == 4:
                lines.append("Zdjęcie ![[%s]]" % self.pick(["okładka.png", "góry.jpg", "Dom", "plan.pdf"]))
            elif k == 5:
                lines.append("- [ ] Przypomnij ⏰ %s %s" % (self.pick(DATES), self.pick(TIMES)))
            else:
                lines.append(self.pick(WORDS) + " tekst")
        eol = "\r\n" if self.chance(0.1) else "\n"
        return eol.join(lines) + (eol if self.chance(0.5) else "")

    def vault(self):
        records = []
        for _ in range(self.r.randrange(3, 14)):
            folder = self.pick(FOLDERS)
            name = self.pick(DATES) if folder == "journals" else self.pick(NAMES)
            path = (folder + "/" if folder else "") + name + ".md"
            if path in self.paths:
                continue
            content = self.note()
            self.paths.append(path)
            self.contents[path] = content
            records.append(["N", path, content])
        for a in ["Książki/okładka.png", "assets/góry.jpg", "plan.pdf", "x-skan.png"]:
            if self.chance(0.5):
                self.paths.append(a)
                records.append(["N", a, ""])
        return records

    # ---- query views --------------------------------------------------------------------------------

    def column(self):
        k = self.r.randrange(6)
        if k == 0:
            return self.pick(["title", "path", "folder", "tags", "mtime", "size", "date", "text", "status", "priority",
                              "due", "scheduled", "start", "done", "created", "tytuł", "termin"])
        if k == 1:
            key = self.pick(KEYS)
            return '"%s"' % key if " " in key else key
        if k == 2:
            f = self.pick(["koszt * 1.23", "upper(status)", "termin.year", "length(file.tasks)", "koszt + (",
                           "reduce(list(1,2,3), (a, b) => a + b)", "file.name", "date(today)", "dur(3 days)",
                           "list(1, \"a\", [[Dom]])", "choice(pilne, \"tak\", \"nie\")", "this.file.name",
                           "Budżet - koszt", "default(cena, 0)"])
            return '"%s = %s"' % (self.pick(["Brutto", "Rok", "X", "Zła", "Łącznie"]), f.replace('"', "'"))
        if k == 3:
            return '"%s = %s"' % (self.pick(["Koszt (zł)", "Kto"]), self.pick(["koszt", "właściciel", "title"]))
        return self.pick(["title", "status", "koszt", "termin", "etykiety", "pilne", "właściciel", "etap"])

    def query(self):
        parts = []
        t = self.pick(["pages", "pages", "tasks", "tasks", "blocks", "reminders"])
        parts.append("type:" + t)
        for _ in range(self.r.randrange(0, 3)):
            k = self.r.randrange(7)
            if k == 0:
                parts.append("tag:" + self.pick(TAGS))
            elif k == 1:
                parts.append("path:" + self.pick(["Projekty/", "Projekty", "Książki", "Projekty/Dom", "journals/", "Projekty/*"]))
            elif k == 2:
                key = self.pick(["status", "etap", "koszt", "pilne", "Budżet"])
                parts.append("%s::%s" % (key, self.pick(["planowany", "\"w toku\"", ">100", "true", "zakupy", "none", "a*"])))
            elif k == 3 and t == "tasks":
                parts.append("status:" + self.pick(["todo", "done", "doing", "todo,doing"]))
            elif k == 4:
                parts.append("-tag:" + self.pick(TAGS))
            elif k == 5:
                parts.append(self.pick(["żółw", "zakupy", "dom"]))
        parts.append("view:" + self.pick(["table", "board", "gallery", "calendar", "list", "table", "board"]))
        if self.chance(0.6):
            parts.append("group:" + self.pick(["status", "priority", "due", "scheduled", "page", "tag", "date",
                                               "etap", "status::", "etykiety", "termin", "pilne", "koszt"]))
        if self.chance(0.5):
            parts.append("sort:" + self.pick(["page", "-koszt", "due", "status::", "-termin", "priority", "path"]))
        if self.chance(0.6):
            parts.append("columns:" + ",".join(self.column() for _ in range(self.r.randrange(1, 6))))
        if self.chance(0.3):
            parts.append("summary:" + ",".join("%s=%s" % (self.pick(["koszt", "termin", "pilne", "status", "title",
                                                                     "brutto", "due", "size"]), self.pick(SUMMARY_FNS))
                                                for _ in range(self.r.randrange(1, 3))))
        if self.chance(0.2):
            parts.append("limit:" + str(self.pick([1, 2, 3, 10])))
        return self.mutate(" ".join(parts))

    def options(self):
        return [self.pick(self.paths + ["Zapytania.md", "Książki/Książki.base", ""]), self.pick(["2026-10-14", "2026-10-31", "2026-03-29"]),
                self.pick(NOWS), self.pick(["", "2026-10-01", "2026-11-15", "2025-10-26"]),
                str(self.pick([1, 1, 7, 3])), str(self.pick([20000000, 20000000, 3000])),
                str(self.pick([500, 500, 3])), self.pick(["Nowe", "", "Notatki/Żółw"])]

    # ---- bases --------------------------------------------------------------------------------------

    def statement(self):
        return self.pick([
            'file.hasTag("%s")' % self.pick(TAGS), 'file.inFolder("%s")' % self.pick(["Projekty", "Książki", "journals"]),
            'status != "zrobione"', 'status == "w toku"', "koszt > 100", "cena >= 30", 'note.etap = "zakupy"',
            "file.ext == \"md\"", "pilne", "!pilne", "file.hasLink(this.file)", "file.name.startsWith(\"D\")",
            "formula.brutto > 50", "/regex/.matches(file.name)", "unknownFunction(1)", "koszt +", "termin < now()",
            "file.mtime > now() - \"1 year\"", "file.size > 100", "etykiety.contains(\"remont\")"])

    def filter_yaml(self, indent, depth=0):
        if depth > 2 or self.chance(0.5):
            st = self.statement()
            return [indent + ("'%s'" % st if '"' in st or ":" in st or st.startswith("!") else st)]
        op = self.pick(["and", "or", "not"])
        out = [indent + op + ":"]
        for _ in range(self.r.randrange(1, 4)):
            sub = self.filter_yaml(indent + "    ", depth + 1)
            out.append(indent + "  - " + sub[0].strip())
            out.extend(sub[1:])
        return out

    def prop(self):
        return self.pick(["file.name", "file.path", "file.folder", "file.tags", "file.mtime", "file.size", "file.ext",
                          "note.status", "status", "koszt", "termin", "formula.brutto", "formula.rok", "autor",
                          "cena", "etykiety", "pilne", "Data zakupu", "formula.zła", "file.links"])

    def base(self):
        lines = []
        if self.chance(0.6):
            lines.append("filters:")
            lines.extend(self.filter_yaml("  "))
        if self.chance(0.6):
            lines.append("formulas:")
            for name, f in self.r.sample([("brutto", "koszt * 1.23"), ("rok", "termin.year"), ("zła", "koszt +"),
                                          ("pętla", "formula.pętla2 + 1"), ("pętla2", "formula.pętla + 1"),
                                          ("na_strone", "formula.brutto / 2"), ("tekst", "status.upper()"),
                                          ("dni", "(now() - file.mtime).days")], self.r.randrange(1, 5)):
                lines.append('  %s: "%s"' % (name, f))
        if self.chance(0.4):
            lines.append("properties:")
            lines.append("  note.autor:\n    displayName: Autor")
            lines.append("  file.name:\n    displayName: \"Tytuł\"")
        if self.chance(0.3):
            lines.append("summaries:")
            lines.append('  Podwójna: "values.length * 2"')
            lines.append('  Zła: "values +"')
        if self.chance(0.9):
            lines.append("views:")
            for _ in range(self.r.randrange(1, 4)):
                lines.append("  - type: " + self.pick(["table", "cards", "list", "kanban", "map", "timeline", "calendar", "board"])
                             + ("   # komentarz" if self.chance(0.2) else ""))
                if self.chance(0.6):
                    lines.append("    name: " + self.pick(["Wszystkie", "Do przeczytania", "Stan", "Żółwie"]))
                if self.chance(0.7):
                    if self.chance(0.5):
                        lines.append("    order: [" + ", ".join(self.prop() for _ in range(self.r.randrange(1, 5))) + "]")
                    else:
                        lines.append("    order:")
                        for _ in range(self.r.randrange(1, 5)):
                            p = self.prop()
                            lines.append("      - " + ('"%s"' % p if " " in p else p))
                if self.chance(0.5):
                    lines.append("    sort:")
                    for _ in range(self.r.randrange(1, 3)):
                        lines.append("      - property: " + self.prop())
                        lines.append("        direction: " + self.pick(["ASC", "DESC", "desc"]))
                if self.chance(0.4):
                    lines.append("    groupBy:\n      property: %s\n      direction: %s" %
                                 (self.pick(["note.status", "status", "etykiety", "file.folder", "autor", "pilne", "formula.rok"]),
                                  self.pick(["ASC", "DESC"])))
                if self.chance(0.2):
                    lines.append("    groupOrder: [" + ", ".join(self.pick(["w toku", "planowany", "null", "nowy", "zrobione"])
                                                             for _ in range(self.r.randrange(1, 4))) + "]")
                if self.chance(0.2):
                    lines.append("    limit: " + str(self.pick([1, 2, 5, 0, -1, "x"])))
                if self.chance(0.3):
                    lines.append("    summaries:")
                    lines.append("      %s: %s" % (self.pick(["koszt", "cena", "note.status", "formula.brutto", "termin"]),
                                                   self.pick(["Sum", "Average", "Earliest", "Podwójna", "Zła", "Nieznana", "unique"])))
                if self.chance(0.3):
                    lines.append("    image: " + self.pick(["okladka", "note.image", "banner", "file.name"]))
                if self.chance(0.3):
                    lines.append("    filters:")
                    lines.extend(self.filter_yaml("      "))
        eol = "\r\n" if self.chance(0.1) else "\n"
        return self.mutate(eol.join(lines) + eol)

    # ---- the rest -----------------------------------------------------------------------------------

    def value(self):
        k = self.r.randrange(6)
        if k == 0:
            return "N"
        if k == 1:
            return "n" + repr(self.r.choice([0.0, 1.0, 2.5, -3.0, 1e15, 1e16, 0.125, 1200.0, 99.5, 1e-12]))
        if k == 2:
            return "b" + self.pick(["0", "1"])
        if k == 3:
            return "l" + I.join(self.pick(WORDS + NAMES).strip() for _ in range(self.r.randrange(0, 3)))
        return "s" + self.pick(WORDS + DATES + [d + " " + t for d in DATES[:3] for t in TIMES] + ["12,5", "1 300,5", "dużo", "[[Dom]]", "2026-02-30", "2026-10-14T09:30"])

    def edit(self):
        content = self.pick(list(self.contents.values()) or ["- [ ] Zadanie\n"])
        n = max(1, content.count("\n") + 1)
        field = self.r.randrange(4)
        key = self.pick(KEYS + ["etap", "budzet", "ąę", "due", "scheduled", "start", "when"])
        line = self.r.randrange(n)
        return ["E", content, str(field), key, self.value(), self.pick(["", "text", "number", "checkbox", "date", "datetime", "list", "tags", "aliases"]),
                self.pick(["0", "1"]), str(line), str(min(n - 1, line + self.r.randrange(3))), self.pick(["2026-10-14", "2026-03-29"])]

    def session(self):
        records = self.vault()
        for _ in range(self.r.randrange(2, 6)):
            records.append(["V"] + self.options() + [self.query()])
        for _ in range(self.r.randrange(1, 4)):
            yaml = self.base()
            records.append(["B"] + self.options() + [str(self.r.randrange(4)), yaml])
            for _ in range(2):
                items = [self.prop() for _ in range(self.r.randrange(0, 4))]
                if self.chance(0.5):
                    records.append(["W", "O", yaml, str(self.r.randrange(3)), I.join(items)])
                else:
                    records.append(["W", "S", yaml, str(self.r.randrange(3)), I.join(p + self.pick(["A", "D"]) for p in items)])
        for _ in range(self.r.randrange(1, 4)):
            records.append(["S", self.pick(SUMMARY_FNS), J.join(self.value() for _ in range(self.r.randrange(0, 6)))])
        for _ in range(self.r.randrange(2, 6)):
            records.append(self.edit())
        for _ in range(self.r.randrange(1, 3)):
            q = self.query().replace("view:", "\nview:" if self.chance(0.3) else "view:")
            if self.chance(0.2):
                q += "\r\n"
            if self.chance(0.2):
                q += " // komentarz sort:x"
            records.append(["O", q, self.pick(["columns", "sort", "group", "view", "summary", "limit"]),
                            self.pick(["", "title,status", "-koszt", "board", "koszt=sum", "5"])])
        records.append(["L", I.join(self.pick(WORDS + NAMES + ["//x", "\"q\"", "„a”"]) for _ in range(self.r.randrange(0, 5)))])
        return records


def main():
    oracle = sys.argv[1]
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 300
    first = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    out_path = sys.argv[4] if len(sys.argv) > 4 else OUT
    sessions = []
    for seed in range(first, first + count):
        sessions.append(R.join(F.join(r) for r in Gen(seed).session()))
    env = dict(os.environ, TZ="Europe/Warsaw", LC_ALL="C.UTF-8")
    proc = subprocess.run([oracle], input="".join(s.encode().hex() + "\n" for s in sessions).encode(),
                          capture_output=True, env=env, check=True)
    answers = proc.stdout.decode().splitlines()
    assert len(answers) == len(sessions), (len(answers), len(sessions))
    with gzip.open(out_path, "wt", encoding="ascii", compresslevel=9) as out:
        for s, a in zip(sessions, answers):
            out.write(s.encode().hex() + "\t" + a + "\n")
    print("wrote", len(sessions), "sessions to", out_path)


if __name__ == "__main__":
    main()
