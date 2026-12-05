#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: sessions of the dataview module and what the C++ answered.

    python3 -I tests/oracle/generate.py <the built oracle> [<sessions> [<first seed> [<output>]]]

The oracle is `oracle.cpp` here (built by build.sh), run with TZ=Europe/Warsaw. A session is a
generated notebook (N records) and what is asked of it: queries (Q), Dataview and Bases
expressions (E), inline queries (I) and CALENDAR tests (C) — generated from the languages'
grammars over the notebook's own names, some mutated (characters dropped, doubled, swapped), and
a fixed list of edge cases (DST gaps and overlaps, limits, odd numbers). Each fixture line: the
session as hex, a tab, the oracle's answer as hex.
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

FOLDERS = ["", "Projekty", "Projekty/Archiwum", "Ludzie", "Książki", "journals", "Notatki/Żółw", "projekty", "x-szkic"]
NAMES = ["Dom", "Ogród", "Garaż", "Jan Kowalski", "Żaneta", "Lalka", "Quo vadis", "Budżet", "Łódź", "Plan 2026",
         "Spotkanie", "Remont", "Zakupy", "🦕 Dino", "Kawa", "Káwa", "Raport", "C#", "20261015 notatka", "x plik"]
KEYS = ["status", "budżet", "termin", "cena", "autor", "ocena", "przeczytana", "tags", "aliases", "Data zakupu",
        "właściciel", "koszt", "postęp", "priorytet", "rola", "gatunki", "date", "due", "nastrój", "telefon",
        "**Pogrubione**", "Due Date", "id", "miasto", "urodzony", "wydano", "strony", "lista", "obiekt"]
WORDS = ["w toku", "planowany", "zrobione", "Zażółć gęślą jaźń", "żółw", "ŻÓŁW", "Łódź", "kawa", "dom", "x",
         "remont łazienki", "a,b,c", "ąę", "🦕", "Káwa", "", "  spacje  ", "1,5", "tak", "true", "False", "nie"]
DATES = ["2026-10-10", "2026-10-14", "2026-10-15", "2026-10-20", "2026-11-02", "2025-10-26", "2026-03-29",
         "2026-02-28", "2024-02-29", "1890-01-01", "2026-12-31", "2027-01-01"]
TIMES = ["09:30", "23:30", "00:00", "02:30", "02:30:15", "12:00", "03:00"]
NOWS = ["2026-10-14T10:00:00", "2025-10-26T02:30:00", "2026-03-29T01:59:00",
        "2026-12-31T23:59:00", "2024-02-29T12:00:00", "2025-10-26T01:30:00", "2026-01-01T00:00:00"]
TAGS = ["#projekt", "#dom", "#praca", "#Praca", "#zakupy", "#klasyka/polska", "#praca/raporty", "#żółw", "#🦕",
        "#Projekt/Dom"]
DURS = ["3 days", "1h 30m", "2 weeks", "1 year", "45 minut", "2 tygodnie", "1 rok", "3 dni 2 godziny",
        "1.5 hours", "1,5 godziny", "0 s", "999999999 weeks", "10 ms", "7 days and 2 hours", "1 mo", "12 lat"]
BDURS = ["1M", "2h", "1 day", "3 weeks", "1y 2M 4d", "-2d", "+1w", "1.5h", "90m", "1S", "10ms", "1 tuesday",
         "1mo", "2 Y", "", "1e3d", "5000000d"]


class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed)
        self.paths = []
        self.keys = list(KEYS)

    def pick(self, xs):
        return self.r.choice(xs)

    def chance(self, p):
        return self.r.random() < p

    # ---- the notebook ------------------------------------------------------------------------------

    def scalar_yaml(self):
        k = self.r.randrange(9)
        if k == 0:
            return str(self.r.choice([0, 1, 7, 250, 3000, 12000, -5, 39.9, 1e21, 0.1]))
        if k == 1:
            return self.pick(DATES) + (" " + self.pick(TIMES) if self.chance(0.3) else "")
        if k == 2:
            return '"[[%s]]"' % self.pick(NAMES)
        if k == 3:
            return self.pick(["true", "false", "null", "~"])
        if k == 4:
            return "[" + ", ".join(self.pick(WORDS + NAMES).replace(",", "") or "a" for _ in range(self.r.randrange(4))) + "]"
        if k == 5:
            return "[[%s]]" % self.pick(NAMES)
        if k == 6:
            return self.pick(DURS)
        if k == 7:
            return '"' + self.pick(WORDS) + '"'
        return self.pick(WORDS) or "tekst"

    def note(self, path):
        lines = []
        if self.chance(0.7):
            lines.append("---")
            for key in self.r.sample(self.keys, self.r.randrange(1, 6)):
                if key == "tags":
                    lines.append("tags: [" + ", ".join(t[1:] for t in self.r.sample(TAGS, 2)) + "]")
                elif key == "aliases":
                    lines.append("aliases: [" + self.pick(NAMES) + "]")
                elif key == "obiekt":
                    lines.append("obiekt:\n  a: 1\n  b: " + self.pick(DATES) + "\n  Pod Klucz: [[Dom]]")
                elif key == "lista":
                    lines.append("lista:\n  - " + self.pick(WORDS or ["x"]) + "\n  - 3\n  - [[Dom]]")
                else:
                    lines.append("%s: %s" % (key, self.scalar_yaml()))
            lines.append("---")
        if self.chance(0.6):
            lines.append("# " + self.pick(NAMES))
        for _ in range(self.r.randrange(1, 9)):
            k = self.r.randrange(10)
            if k == 0:
                lines.append("%s:: %s" % (self.pick(self.keys), self.scalar_yaml().strip('"')))
            elif k == 1:
                lines.append("Tekst [%s:: %s] i (%s:: %s) dalej." % (self.pick(self.keys), self.pick(WORDS),
                                                                       self.pick(self.keys), self.pick(DATES)))
            elif k in (2, 3):
                indent = "  " * self.r.randrange(3) if self.chance(0.4) else ""
                mark = self.pick([" ", "x", "/", "-", " "])
                extra = ""
                if self.chance(0.5):
                    extra += " 📅 " + self.pick(DATES)
                if self.chance(0.3):
                    extra += " ✅ " + self.pick(DATES)
                if self.chance(0.3):
                    extra += " " + self.pick(TAGS)
                if self.chance(0.2):
                    extra += " [due:: %s]" % self.pick(DATES)
                if self.chance(0.2):
                    extra += " ^blok%d" % self.r.randrange(5)
                lines.append("%s- [%s] %s%s" % (indent, mark, self.pick(WORDS) or "zadanie", extra))
            elif k == 4:
                lines.append("- Link do [[%s]] i [[%s#%s|%s]]." % (self.pick(NAMES), self.pick(NAMES), self.pick(NAMES),
                                                                  self.pick(WORDS)))
            elif k == 5:
                lines.append("## " + self.pick(NAMES))
            elif k == 6:
                lines.append("Embed ![[%s]] %s" % (self.pick(["okładka.png", "Dom", "plan.pdf"]), self.pick(TAGS)))
            elif k == 7:
                lines.append("- %s %s" % (self.pick(WORDS), self.pick(TAGS)))
            elif k == 8:
                lines.append("```dataview\nLIST FROM #projekt\n```")
            else:
                lines.append(self.pick(WORDS) + " [link](https://example.com) " + self.pick(WORDS))
        return ("\r\n" if self.chance(0.1) else "\n").join(lines)

    def vault(self):
        records = []
        for _ in range(self.r.randrange(4, 18)):
            folder = self.pick(FOLDERS)
            name = self.pick(NAMES)
            if folder == "journals" and self.chance(0.7):
                name = self.pick(DATES)
            path = (folder + "/" if folder else "") + name + ".md"
            if path in self.paths:
                continue
            self.paths.append(path)
            records.append(["N", path, self.note(path)])
        for a in ["Książki/okładka.png", "plan.pdf", "x-skan.png"]:
            if self.chance(0.5):
                self.paths.append(a)
                records.append(["N", a, ""])
        return records

    # ---- Dataview expressions ------------------------------------------------------------------------

    def field(self):
        k = self.r.randrange(8)
        if k == 0:
            return "file." + self.pick(["name", "path", "folder", "ext", "link", "size", "ctime", "cday", "mtime",
                                         "mday", "day", "tags", "etags", "inlinks", "outlinks", "aliases", "tasks",
                                         "lists", "frontmatter", "starred"])
        if k == 1:
            return "this.file." + self.pick(["name", "folder", "link", "tasks"])
        if k == 2:
            return self.pick(["row", "this"]) + '["%s"]' % self.pick(self.keys)
        if k == 3:
            return "file.tasks[%d].%s" % (self.r.randrange(3), self.pick(["text", "status", "completed", "due", "line",
                                                                          "section", "link", "children", "parent",
                                                                          "fullyCompleted", "tags", "outlinks"]))
        if k == 4:
            return self.pick(["autor", "właściciel", "rola"]) + "." + self.pick(["file.name", "miasto", "path", "urodzony"])
        key = self.pick(self.keys)
        return key.replace("*", "").replace(" ", "-").lower() if " " in key or "*" in key else key

    def literal(self):
        k = self.r.randrange(9)
        if k == 0:
            return str(self.r.choice([0, 1, 2, 3, 7, 10, 100, 1.5, 0.25, 1000000, 123456789012]))
        if k == 1:
            return '"%s"' % self.pick(WORDS).replace('"', "")
        if k == 2:
            return "date(%s)" % self.pick(DATES + ["today", "now", "sow", "eow", "som", "eom", "soy", "eoy", "tomorrow",
                                                  "yesterday", DATES[0] + "T" + self.pick(TIMES)])
        if k == 3:
            return "dur(%s)" % self.pick(DURS)
        if k == 4:
            return "[[%s]]" % self.pick(NAMES + ["", "Dom#Dom", "Nie ma", "Dom|Domek"])
        if k == 5:
            return self.pick(["true", "false", "null"])
        if k == 6:
            return "list(%s)" % ", ".join(self.literal() for _ in range(self.r.randrange(4)))
        if k == 7:
            return 'date("%s %s")' % (self.pick(DATES), self.pick(TIMES))
        return '"%s"' % self.pick(DATES)

    FUNCS = [("contains", 2), ("icontains", 2), ("econtains", 2), ("containsword", 2), ("length", 1), ("lower", 1),
             ("upper", 1), ("startswith", 2), ("endswith", 2), ("replace", 3), ("split", 2), ("join", 1),
             ("join", 2), ("substring", 2), ("substring", 3), ("padleft", 2), ("padright", 3), ("truncate", 2),
             ("date", 1), ("dur", 1), ("number", 1), ("string", 1), ("link", 1), ("link", 2), ("embed", 1),
             ("elink", 2), ("typeof", 1), ("default", 2), ("ldefault", 2), ("choice", 3), ("round", 1), ("round", 2),
             ("trunc", 1), ("floor", 1), ("ceil", 1), ("min", 3), ("max", 1), ("sum", 1), ("product", 1),
             ("average", 1), ("sort", 1), ("reverse", 1), ("unique", 1), ("flat", 1), ("slice", 2), ("slice", 3),
             ("any", 1), ("all", 1), ("none", 1), ("nonnull", 3), ("firstvalue", 2), ("extract", 2), ("list", 2),
             ("object", 4), ("meta", 1), ("dateformat", 2), ("striptime", 1), ("localtime", 1), ("display", 1),
             ("date", 2), ("reduce", 2)]

    def lam(self, depth, params=("x",)):
        return "(%s) => %s" % (", ".join(params), self.expr(depth + 1, extra=params))

    def call(self, depth, extra):
        k = self.r.randrange(10)
        if k == 0:
            return "map(%s, %s)" % (self.expr(depth + 1, extra), self.lam(depth))
        if k == 1:
            return "filter(%s, %s)" % (self.expr(depth + 1, extra), self.lam(depth))
        if k == 2:
            return "reduce(%s, %s)" % (self.expr(depth + 1, extra), self.lam(depth, ("a", "b")))
        if k == 3:
            return "sort(%s, %s)" % (self.expr(depth + 1, extra), self.lam(depth))
        if k == 4:
            return "%s(%s, %s)" % (self.pick(["minby", "maxby", "any", "all", "none"]), self.expr(depth + 1, extra),
                                   self.lam(depth))
        if k == 5:
            fmt = self.pick(['"dd.MM.yyyy"', '"EEEE, d MMMM \'r.\'"', '"yyyy-MM-dd HH:mm:ss.SSS"', '"h a"',
                             '"W kkkk q o"', '"yy L LLL LLLL"', '"c ccc cccc E"', '"\'niedomknięte"'])
            return "dateformat(%s, %s)" % (self.expr(depth + 1, extra), fmt)
        if k == 6:
            text, fmt = self.pick([('"15.10.2026"', '"dd.MM.yyyy"'), ('"2026/10/15 9:05"', '"yyyy/MM/dd H:mm"'),
                                   ('"15 October 2026"', '"d MMMM yyyy"'), ('"10/15/26 3 PM"', '"MM/dd/yy h a"'),
                                   ('"xx"', '"dd.MM"'), ('"15.10.2026"', '"dd.MM.yyyy Q"')])
            return "date(%s, %s)" % (text, fmt)
        name, n = self.pick(self.FUNCS)
        return "%s(%s)" % (name, ", ".join(self.expr(depth + 1, extra) for _ in range(n)))

    def expr(self, depth=0, extra=()):
        if depth > 3 or self.chance(0.3):
            k = self.r.randrange(4)
            if k == 0 and extra:
                return self.pick(list(extra)) + (("." + self.pick(["text", "length", "days", "year", "name"]))
                                                 if self.chance(0.2) else "")
            if k <= 1:
                return self.field()
            return self.literal()
        k = self.r.randrange(8)
        if k == 0:
            op = self.pick(["+", "-", "*", "/", "%", "=", "!=", "<", "<=", ">", ">=", "AND", "OR", "and", "or", "&&",
                            "||", "=="])
            return "%s %s %s" % (self.expr(depth + 1, extra), op, self.expr(depth + 1, extra))
        if k == 1:
            return "(%s)" % self.expr(depth + 1, extra)
        if k == 2:
            return self.pick(["!", "-"]) + self.expr(depth + 1, extra)
        if k == 3:
            return "%s[%s]" % (self.expr(depth + 1, extra), self.pick(["0", "1", "-1", '"name"', '"status"', "1.5"]))
        if k == 4:
            return "[%s]" % ", ".join(self.expr(depth + 1, extra) for _ in range(self.r.randrange(4)))
        return self.call(depth, extra)

    # ---- queries -------------------------------------------------------------------------------------

    def source(self, depth=0):
        k = self.r.randrange(9 if depth < 2 else 5)
        if k == 0:
            return self.pick(TAGS + ["#PROJEKT", "#praca/"])
        if k == 1:
            return '"%s"' % self.pick(FOLDERS + ["Projekty/Dom", "Projekty/Dom.md", "/Projekty/", "ludzie"])
        if k == 2:
            return "[[%s]]" % self.pick(NAMES + [""])
        if k == 3:
            return "outgoing([[%s]])" % self.pick(NAMES)
        if k == 4:
            return self.pick(TAGS)
        if k == 5:
            return "%s %s %s" % (self.source(depth + 1), self.pick(["AND", "OR", "and", "or", "&", "|"]),
                                 self.source(depth + 1))
        if k == 6:
            return self.pick(["-", "!"]) + self.source(depth + 1)
        return "(%s)" % self.source(depth + 1)

    def query(self):
        kind = self.pick(["LIST", "TABLE", "TASK", "CALENDAR", "list", "table", "task"])
        parts = [kind]
        if kind.upper() in ("LIST", "TABLE") and self.chance(0.3):
            parts.append("WITHOUT ID")
        if kind.upper() == "CALENDAR":
            parts.append(self.pick(["file.day", "termin", "date(today)", "due", "file.mtime", "date", self.expr(1)]))
        elif kind.upper() == "LIST" and self.chance(0.5):
            parts.append(self.expr(1))
        elif kind.upper() == "TABLE":
            cols = []
            for _ in range(self.r.randrange(1, 4)):
                c = self.expr(1)
                if self.chance(0.3):
                    c += " AS " + self.pick(['"Kolumna"', "Nazwa", '"Żółw ąę"'])
                cols.append(c)
            parts.append(", ".join(cols))
        if self.chance(0.6):
            parts.append("FROM " + self.source())
        for _ in range(self.r.randrange(4)):
            k = self.r.randrange(6)
            if k == 0:
                parts.append("WHERE " + self.expr(1))
            elif k == 1:
                keys = [self.expr(2) + self.pick(["", " ASC", " DESC", " desc"]) for _ in range(self.r.randrange(1, 3))]
                parts.append("SORT " + ", ".join(keys))
            elif k == 2:
                parts.append("GROUP BY " + self.expr(2) + (" AS " + self.pick(["Grupa", '"Klucz"', "key"]) if self.chance(0.3) else ""))
            elif k == 3:
                parts.append("FLATTEN " + self.pick(["file.tasks", "file.etags", "tags", "file.outlinks", "gatunki", self.expr(2)])
                             + (" AS " + self.pick(["T", "x"]) if self.chance(0.5) else ""))
            elif k == 4:
                parts.append("LIMIT %s" % self.pick(["1", "2", "5", "0", "100001", "3.5", "dużo"]))
            else:
                parts.append("// komentarz")
        sep = self.pick(["\n", " ", "\n  "])
        return sep.join(parts)

    # ---- Bases expressions ---------------------------------------------------------------------------

    METHODS = [("isTruthy", 0), ("isType", 1), ("toString", 0), ("isEmpty", 0), ("contains", 1), ("containsAll", 2),
               ("containsAny", 2), ("startsWith", 1), ("endsWith", 1), ("lower", 0), ("upper", 0), ("title", 0),
               ("trim", 0), ("reverse", 0), ("repeat", 1), ("slice", 1), ("slice", 2), ("split", 1), ("split", 2),
               ("replace", 2), ("abs", 0), ("ceil", 0), ("floor", 0), ("round", 0), ("round", 1), ("toFixed", 1),
               ("date", 0), ("format", 1), ("time", 0), ("relative", 0), ("flat", 0), ("join", 0), ("join", 1),
               ("sort", 0), ("unique", 0), ("asFile", 0), ("linksTo", 1), ("asLink", 0), ("hasLink", 1),
               ("hasProperty", 1), ("hasTag", 1), ("hasTag", 2), ("inFolder", 1), ("keys", 0), ("values", 0),
               ("mean", 0), ("average", 0), ("sum", 0), ("min", 0), ("max", 0), ("median", 0), ("stddev", 0),
               ("length", 0)]
    GLOBALS = [("if", 2), ("if", 3), ("date", 1), ("duration", 1), ("file", 1), ("link", 1), ("link", 2), ("list", 1),
               ("max", 2), ("min", 3), ("now", 0), ("today", 0), ("number", 1), ("escapeHTML", 1), ("html", 1),
               ("image", 1), ("icon", 1)]

    def bliteral(self):
        k = self.r.randrange(7)
        if k == 0:
            return str(self.r.choice([0, 1, 2, 5, 7, 2.5, -3, 1e3, 0.125]))
        if k == 1:
            return self.pick(['"%s"', "'%s'", "`%s`"]) % self.pick(WORDS).replace('"', "").replace("'", "")
        if k == 2:
            return '"%s"' % self.pick(BDURS)
        if k == 3:
            return 'date("%s%s")' % (self.pick(DATES), self.pick(["", " " + self.pick(TIMES), "T10:00:00Z", "T25:00"]))
        if k == 4:
            return self.pick(["true", "false", "null", "undefined"])
        if k == 5:
            return "[%s]" % ", ".join(self.bliteral() for _ in range(self.r.randrange(4)))
        return '{"a": %s, b: %s}' % (self.bliteral(), self.bliteral())

    def bprop(self):
        k = self.r.randrange(6)
        if k == 0:
            return "file." + self.pick(["name", "basename", "path", "folder", "ext", "size", "ctime", "mtime", "tags",
                                         "links", "backlinks", "embeds", "properties", "file"])
        if k == 1:
            return "note." + self.pick(self.keys).replace("*", "").replace(" ", "_")
        if k == 2:
            return 'note["%s"]' % self.pick(self.keys)
        if k == 3:
            return "this.file." + self.pick(["name", "folder", "path"])
        if k == 4:
            return self.pick(["formula.x", "values", "file", "this"])
        return self.pick(self.keys).replace("*", "").replace(" ", "_")

    def bexpr(self, depth=0):
        if depth > 3 or self.chance(0.3):
            return self.bprop() if self.chance(0.5) else self.bliteral()
        k = self.r.randrange(7)
        if k == 0:
            op = self.pick(["+", "-", "*", "/", "%", "==", "!=", "===", "!==", "<", "<=", ">", ">=", "&&", "||", "="])
            return "%s %s %s" % (self.bexpr(depth + 1), op, self.bexpr(depth + 1))
        if k == 1:
            return self.pick(["!", "-", "+"]) + self.bexpr(depth + 1)
        if k == 2:
            return "(%s)" % self.bexpr(depth + 1)
        if k in (3, 4):
            name, n = self.pick(self.METHODS)
            if name in ("filter", "map"):
                pass
            return "(%s).%s(%s)" % (self.bexpr(depth + 1), name, ", ".join(self.bexpr(depth + 1) for _ in range(n)))
        if k == 5:
            m = self.pick(["filter", "map", "reduce"])
            body = self.pick(["value > 2", "value + 1", "index", "acc + value", "value.length", 'value == "x"'])
            args = body + (", 0" if m == "reduce" else "")
            return "%s.%s(%s)" % (self.pick(["[1, 2, 3, 4]", "gatunki", "file.tags", "[\"a\", \"bb\"]"]), m, args)
        name, n = self.pick(self.GLOBALS)
        return "%s(%s)" % (name, ", ".join(self.bexpr(depth + 1) for _ in range(n)))

    # ---- mutations -----------------------------------------------------------------------------------

    def mutate(self, text):
        chars = list(text)
        for _ in range(self.r.randrange(1, 4)):
            if not chars:
                break
            i = self.r.randrange(len(chars))
            k = self.r.randrange(4)
            if k == 0:
                del chars[i]
            elif k == 1:
                chars.insert(i, chars[i])
            elif k == 2 and i + 1 < len(chars):
                chars[i], chars[i + 1] = chars[i + 1], chars[i]
            else:
                chars.insert(i, self.pick(list("()[]\"'#,.!-+:=<>/\\ \nąż🦕|&`{}")))
        return "".join(chars)

    def now(self):
        return self.pick(NOWS)

    def current(self):
        return self.pick(self.paths + ["Nie ma.md", "", "Książki/okładka.png"]) if self.paths else ""

    def session(self):
        records = self.vault()
        steps = lambda: self.pick(["20000000", "20000000", "20000000", "300", "5000"])
        for _ in range(self.r.randrange(8, 20)):
            q = self.query()
            if self.chance(0.15):
                q = self.mutate(q)
            records.append(["Q", self.current(), self.now(), steps(), self.pick(["500", "2", "1"]), q])
        for _ in range(self.r.randrange(8, 20)):
            e = self.expr()
            if self.chance(0.1):
                e = self.mutate(e)
            records.append(["E", "D", self.current(), self.now(), steps(), self.pick(self.paths or ["a.md"]), e])
        for _ in range(self.r.randrange(8, 20)):
            e = self.bexpr()
            if self.chance(0.1):
                e = self.mutate(e)
            records.append(["E", "B", self.current(), self.now(), steps(), self.pick(self.paths or ["a.md"]), e])
        for _ in range(self.r.randrange(3, 8)):
            e = self.expr() if self.chance(0.8) else self.mutate(self.expr())
            records.append(["I", self.current(), self.now(), steps(), e])
        for _ in range(self.r.randrange(1, 4)):
            records.append(["C", self.mutate("// x\n" + self.query()) if self.chance(0.5) else self.query()])
        return records


# Edge cases: asked of the first session's notebook too.
FIXED_D = [
    "date(\"2026-03-29 02:30\")", "date(\"2025-10-26 02:30\")", "date(\"2026-03-29 02:30\") + dur(1 hour)",
    "date(\"2025-10-26 02:30\") + dur(1 hour)", "date(\"2025-10-26 01:30\") + dur(1 day)",
    "date(\"2026-03-29 02:30\") = date(\"2026-03-29 03:30\")", "date(\"2025-10-26 03:30\") - date(\"2025-10-26 01:30\")",
    "date(\"2026-03-28 02:30\") + dur(1 day)", "date(\"2026-01-31\") + dur(1 mo)", "date(\"2024-02-29\") + dur(1 year)",
    "date(now).ts", "date(today).week", "date(\"2027-01-01\").weekyear", "date(\"2026-10-15T09:30:15.250+02:00\")",
    "date(\"2026-10\")", "date(\"0000-05\")", "date(1761440400000)", "date(-1)", "date(1e300)",
    "dur(999999999 weeks) + dur(999999999 weeks)", "-dur(3 days)", "dur(1 day) * 0.5", "dur(3 days) / 2",
    "dur(1 mo) * (1/3)", "1/0", "0/0", "5 % 0", "-0", "0.1 + 0.2", "1e15", "123456789012345678",
    "1/3", "2/3 * 3", "round(2.5)", "round(-2.5)", "round(1.005, 2)", "trunc(-1.7)", "number(\"-12.5e3\")",
    "\"a\" + null", "null + 1", "[1, 2] + [3]", "\"x\" + [1, 2]", "\"x\" + date(2026-10-15)", "\"x\" + dur(90 minutes)",
    "\"x\" + [[Dom]]", "\"x\" + object(\"a\", 1)", "string(list(list(1, 2), list()))", "length(\"🦕żółw\")",
    "substring(\"🦕ab\", 1, 3)", "padleft(\"ą\", 5, \"🦕\")", "truncate(\"Zażółć gęślą\", 5, \"…\")",
    "upper(\"ß straße ǆ\")", "lower(\"İSTANBUL ŻÓŁW\")", "containsword(\"Ala ma kota\", \"MA\")",
    "icontains(\"ŻÓŁW\", \"żółw\")", "split(\"a,,b\", \",\", 2)", "replace(\"aaa\", \"a\", \"bb\")",
    "sort(list(3, \"a\", null, date(today), dur(1 day), [[Dom]], true, list(1)))", "sort(list(\"b\", \"A\", \"a\", \"B\", \"ą\", \"Z\"))",
    "unique(list(1, \"1\", 1.0, [[Dom]], [[Dom|x]]))", "max(\"a\", \"B\")", "min(list())", "sum(list())", "average(list(\"a\"))",
    "reduce(list(1, 2, 3), \"-\")", "reduce(list(true, false), \"&\")", "reduce(list(1, 2), \"^\")",
    "sort(list(3, 1, 2), (a, b) => b - a)", "flat(list(1, list(2, list(3, list(4)))), 2)", "slice(list(1, 2, 3), -10, 10)",
    "dateformat(date(now), \"yyyy-MM-dd'T'HH:mm:ss.SSS EEE ccc W o q k\")", "date(\"31.02.2026\", \"dd.MM.yyyy\")",
    "date(\"7.3.26\", \"d.M.yy\")", "date(\"2026-10-15 13:45\", \"yyyy-MM-dd HH:mm\")", "meta([[Dom#^blok1]])",
    "meta(link(\"Dom#Dom\", \"x\"))", "embed([[Dom]], false)", "elink(\"https://a.pl/x y\")", "typeof((x) => x)",
    "(x) => x", "object(\"Klucz Duży\", 1, \"b\")", "extract(this, \"file\", \"brak\")", "this", "row", "file",
    "file.frontmatter", "file.tasks", "file.lists[0]", "file.day", "file.mtime", "file.cday", "file.size",
    "[[Dom]].file.name", "[[Nie ma]].path", "[[Nie ma]].file", "[[]]", "[[#Dom]]", "![[okładka.png]]",
    "display(list([[Dom]], date(today), null))", "choice(list(), 1, 2)", "default(list(1, null), 0)",
    "ldefault(null, 3)", "firstvalue(null, null, 3)", "nonnull()", "any()", "all(list())", "none(list(1))",
    "minby(list(), (x) => x)", "maxby(list(3, 1), (x) => -x)", "localtime(date(now))", "striptime(1)",
    "date(today) - date(now)", "date(\"2026-10-15\") > \"2026-10-14\"", "list(1, 2) < list(1, 3)",
    "object(\"a\", 1) = object(\"a\", 1)", "[[Dom]] = [[Projekty/Dom]]", "[[Dom#a]] = [[Dom#b]]",
]
FIXED_B = [
    "date(\"2026-03-29 02:30\") + \"1h\"", "date(\"2025-10-26 02:30\").format(\"X x\")", "now() - \"1M\"",
    "date(\"2026-01-31\") + \"1M\"", "date(\"2026-10-15\") + \"1 tuesday\"", "date(\"2026-10-15\") - \"x\"",
    "date(\"2026-10-15 9:05\")", "date(\"2026-10-15T09:05:00.123Z\")", "date(\"2026-1-5\")", "date(\"20261015\")",
    "date(\"2026-10-15\").format(\"Do MMM YYYY dd d ddd dddd A a h:mm SSS Q W WW [lit] YY\")",
    "date(\"2026-10-01\").format(\"Do\") + date(\"2026-10-02\").format(\"Do\") + date(\"2026-10-03\").format(\"Do\") + date(\"2026-10-11\").format(\"Do\")",
    "date(\"2026-10-15 23:30\").relative()", "date(\"2020-01-01\").relative()", "(now() + \"40m\").relative()",
    "(now() - \"20d\").relative()", "(now() + \"100d\").relative()", "duration(\"1y 2M 4d\") * 2",
    "duration(\"2h\") / 0", "duration(\"2h\") / 3", "3 * duration(\"1d\")", "number(date(\"2026-10-15\"))",
    "number(duration(\"1M\"))", "number(\" 12 \")", "number(\"nan\")", "number(\"1e400\")", "(1/3).toFixed(20)",
    "(-1.5).round()", "(1e21).toFixed(2)", "\"żółw\".title()", "\"jan-maria kowalska\".title()", "\"ǆemal\".title()",
    "\"🦕ab\".slice(1)", "\"🦕ab\".length", "\"a\".repeat(-1)", "\"a\".repeat(2.9)", "\"a,b,c\".split(\",\", 1.9)",
    "\"a,b\".split(\"\")", "\"x\".split(\"\", 0)", "[1, \"1\", 1].unique()", "[[1, [2]], 3].flat()", "[3, 1, 2].sort()",
    "[1, 2, 3].slice(-2)", "[1, 2, 3].slice(5, 1)", "[1, 2, 3].join()", "[\"a\", null].join(\"-\")", "[].mean()",
    "[1, 2, 3, 4].median()", "[1, 2].stddev()", "[\"a\", 2, 3].sum()", "[3, \"a\", 1].min()", "max()", "min(null, 2)",
    "list(null)", "list([1])", "if(0, 1)", "\"a\" == \"a\"", "1 == \"1\"", "null == null", "[1] == [1]",
    "file == this", "file.file == file", "file.asLink() == this.file.asLink()", "link(\"Dom\") == \"Dom\"",
    "link(\"Nie ma\") == \"Nie ma\"", "link(\"[[Dom|x]]\")", "link(\"Dom#Dom\", \"tekst\")", "link(file)", "link(this, \"t\")",
    "image(\"https://a.pl/x.png\")", "image(link(\"Dom\"))", "icon(\"star\")", "escapeHTML(\"<a href='x'>&</a>\")",
    "file.properties", "file.embeds", "file.backlinks", "file.links", "file.isType(\"object\")",
    "values.isType(\"null\")", "this.isEmpty()", "note.isEmpty()", "file.isEmpty()", "{}.isEmpty()",
    "file.hasTag(\"#Projekt\")", "file.hasTag(\"\")", "file.inFolder(\"/\")", "file.inFolder(\"PROJEKTY/\")",
    "file.hasLink(file)", "file.linksTo(\"Dom\")", "file.hasProperty(\"Status\")", "note.keys()", "note.values()",
    "file.keys()", "\"a\" < \"b\"", "1 < \"2\"", "null < 1", "date(\"2026-10-15\") < \"2026-10-16\"",
    "\"2026-10-16\" > date(\"2026-10-15\")", "date(\"2026-10-15\") < 5", "duration(\"1d\") < duration(\"25h\")",
    "-\"a\"", "!null", "+\"a\"", "1e3 + .5", "0x10", "a.b.c.d", "note.status.lower().upper()", "formula.x",
    "formula[\"y z\"]", "value", "index", "acc", "undefined", "this.cena", "cena.isType(\"text\")",
]


def main():
    oracle = sys.argv[1]
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 300
    first = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    out_path = sys.argv[4] if len(sys.argv) > 4 else OUT
    sessions = []
    for seed in range(first, first + count):
        g = Gen(seed)
        records = g.session()
        if seed < 4:
            for e in FIXED_D:
                records.append(["E", "D", g.current(), g.pick(NOWS), "20000000", g.pick(g.paths or ["a.md"]), e])
                records.append(["I", g.current(), g.pick(NOWS), "20000000", e])
            for e in FIXED_B:
                records.append(["E", "B", g.current(), g.pick(NOWS), "20000000", g.pick(g.paths or ["a.md"]), e])
        sessions.append(R.join(F.join(r) for r in records))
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
