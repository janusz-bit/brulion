#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: sessions of the reminders module and what the C++ answered.

    python3 -I tests/oracle/generate.py <the built oracle> [<sessions> [<first seed> [<output>]]]

The oracle is `oracle.cpp` here (built by build.sh), run with TZ=Europe/Warsaw. A session is a
generated notebook (N records: tasks, reminders, alarms, series, bare bullets, Logseq planning,
`(@…)`, links, emphasis, code, CRLF) and what is asked of it: upcoming notifications (U) and
windows (B) around the changes of time (2026-03-29, 2026-10-25), month ends and leap days
(2024-02-29, 2028-02-29), calendars (C) and day plans (D), snoozes (Z), plain-text titles (P) and
scheduler runs (K: clock steps, checks, refreshes, restarts, edits, settings, missed reminders) —
some notes edited or removed (N, X) between the questions. Each fixture line: the session as hex,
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

DAYS = ["2026-03-27", "2026-03-28", "2026-03-29", "2026-03-30", "2026-10-23", "2026-10-24", "2026-10-25",
        "2026-10-26", "2026-10-14", "2026-10-15", "2026-10-31", "2026-11-01", "2026-01-31", "2026-02-28",
        "2026-12-31", "2027-01-01", "2024-02-29", "2028-02-28", "2028-02-29", "2028-03-01", "2026-09-30",
        "2026-08-31", "2026-04-30", "2027-03-28"]
TIMES = ["02:30", "02:00", "03:00", "01:59", "00:00", "23:59", "08:00", "12:00", "09:15", "18:45", "02:59", "03:30"]
RULES = ["every day", "every week", "every week on Monday, Friday", "every month on the last",
         "every month on the 31st", "co 2 dni", "every year", "every weekday", "codziennie",
         "co tydzień w środę", "co jakiś czas", "every day when done", "every 3 months", "co miesiąc 29.",
         "every 2 weeks on Sunday"]
NAMES = ["Zdrowie", "Projekty/Dom", "Ż", "żółw", "x/Ala", "Praca", "Łódź", "🦕 Dino", "Spotkania"]
WORDS = ["Leki", "Zażółć gęślą jaźń", "Odebrać paczkę", "Basen", "**ważne**", "==pilne==", "~~stare~~", "`kod`",
         "[[Ludzie/Łucja|Łucji]]", "[[Projekty/Dom#Plan]]", "[strona](https://example.com)", "https://brulion.app",
         "((blok1))", "((brak))", "snake__case__name", "2 ** 3", "a**b", "😀😀", "Ąę", "#praca", "__init__",
         "𝐀__b__", "x ``a ` b`` y"]
STATUSES = ["[ ]", "[x]", "[/]", "[-]", "[>]", "TODO", "DONE", "LATER", "CANCELED"]
NOWS = ["2026-03-29T01:30:00", "2026-03-28T12:00:00", "2026-03-29T03:10:00", "2026-10-25T01:45:00",
        "2026-10-25T02:30:00", "2026-10-24T12:00:00", "2026-10-14T08:00:00", "2026-10-31T23:59:30",
        "2028-02-28T22:00:00", "2026-12-31T23:30:00", "2024-02-29T09:00:00", "2026-02-28T08:00:30",
        "2026-03-29T02:30:00"]


class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed)
        self.contents = {}

    def pick(self, xs):
        return self.r.choice(xs)

    def chance(self, p):
        return self.r.random() < p

    def day(self):
        return self.pick(DAYS)

    def time(self):
        if self.chance(0.2):
            return "%02d:%02d" % (self.r.randrange(24), self.r.randrange(60))
        return self.pick(TIMES)

    def when(self):
        return self.day() + ("" if self.chance(0.15) else " " + self.time())

    def text(self):
        return " ".join(self.pick(WORDS) for _ in range(self.r.randrange(0, 4)))

    def reminder(self):
        k = self.r.randrange(10)
        if k == 0:
            return "(@%s)" % self.when()
        return ("⏰! " if k < 3 else "⏰ ") + self.when()

    def line(self):
        k = self.r.randrange(14)
        rule = (" 🔁 " + self.pick(RULES)) if self.chance(0.35) else ""
        if k < 5:
            dates = ""
            for emoji in ["📅", "⏳", "🛫"]:
                if self.chance(0.3):
                    dates += " %s %s" % (emoji, self.when() if self.chance(0.3) else self.day())
            done = (" ✅ " + self.day()) if self.chance(0.15) else ""
            rems = "".join(" " + self.reminder() for _ in range(self.r.randrange(0, 3)))
            return "- %s %s%s%s%s%s" % (self.pick(STATUSES), self.text(), dates, rule, rems, done)
        if k < 8:
            return "- %s%s %s" % (self.text(), rule, self.reminder())
        if k == 8:
            return "%s- %s%s" % (self.pick(["  ", "\t", "    "]), self.reminder(), rule if self.chance(0.3) else "")
        if k == 9:
            return "- TODO %s %s\n  %s: <%s .+1%s>" % (self.text(), self.reminder(), self.pick(["SCHEDULED", "DEADLINE"]),
                                                       self.day(), self.pick(["d", "w", "m"]))
        if k == 10:
            return self.pick(["# Nagłówek " + self.reminder(), "Akapit " + self.text() + " " + self.reminder(),
                              "> - " + self.reminder(), "```\n⏰ 2026-10-14 12:00\n```", "- treść bloku ^blok1",
                              "zadania:: ignoruj", "- `⏰ 2026-10-14 12:00` " + self.reminder()])
        if k == 11:
            return "- " + self.pick(WORDS) * self.r.randrange(1, 40) + " " + self.reminder()
        if k == 12:
            return "- [ ] %s %s 🔁 %s %s" % (self.text(), "📅 " + self.day(), self.pick(RULES), self.reminder())
        return "- %s" % self.text()

    def content(self):
        eol = "\r\n" if self.chance(0.1) else "\n"
        lines = [self.line() for _ in range(self.r.randrange(1, 8))]
        return eol.join(lines).replace("\n", eol) + (eol if self.chance(0.5) else "")

    def path(self):
        if self.chance(0.3):
            return "journals/%s.md" % self.day()
        return self.pick(NAMES) + ".md"

    def vault(self):
        out = []
        for _ in range(self.r.randrange(1, 6)):
            p = self.path()
            c = self.content()
            self.contents[p] = c
            out.append(["N", p, c])
        return out

    def now(self):
        if self.chance(0.6):
            return self.pick(NOWS)
        return "%sT%s:%02d" % (self.day(), self.time(), self.pick([0, 0, 30, 59]))

    def snooze(self):
        content = self.pick(list(self.contents.values()) or ["- A ⏰ 2026-10-15 09:00"])
        n = content.count("\n") + 1
        return ["Z", content, str(self.r.randrange(n + 1)), self.now()]

    def scheduler(self):
        steps = []
        y, m, d = 2026, 10, 14
        t = self.now()
        steps.append("t" + t)
        if self.chance(0.3):
            steps.append(self.pick(["h1", "h0", "h40", "m3", "a1", "a30", "l1", "l2"]))
        steps.append("s")
        for _ in range(self.r.randrange(2, 9)):
            k = self.r.randrange(12)
            if k < 4:
                steps.append("t" + self.now())
                steps.append(self.pick(["c", "c", "r"]))
            elif k == 4:
                steps.append("x")
                steps.append("t" + self.now())
                steps.append("s")
            elif k == 5:
                p = self.path()
                steps.append("e" + p + J + self.content())
            elif k == 6 and self.contents:
                steps.append("o" + self.pick(list(self.contents)))
            elif k == 7:
                steps.append(self.pick(["h2", "h14", "m1", "m64", "a5", "a60", "l0", "l1"]))
            elif k == 8:
                steps.append(self.pick(["d", "q"]))
            else:
                steps.append(self.pick(["c", "r"]))
        return ["K", self.pick(["0", "0", "1"]), I.join(steps)]

    def session(self):
        records = self.vault()
        for _ in range(self.r.randrange(1, 5)):
            k = self.r.randrange(8)
            if k < 3:
                records.append(["U", self.now(), str(self.pick([0, 1, 3, 14, 40, 400])),
                                str(self.pick([0, 1, 5, 64, 1000])), str(self.r.randrange(3))])
            elif k == 3:
                a, b = sorted([self.now(), self.now()])
                if self.chance(0.1):
                    a, b = b, a
                records.append(["B", a, b, str(self.r.randrange(3))])
            elif k == 4:
                a, b = sorted([self.day(), self.day()])
                records.append(["C", a, b])
            elif k == 5:
                d = self.day()
                records.append(["D", d[:8] + "01", d[:8] + "28", d])
            elif k == 6:
                records.append(self.snooze())
            else:
                records.append(["P", " ".join(self.pick(WORDS) for _ in range(self.r.randrange(1, 6)))])
            if self.chance(0.2) and self.contents:
                p = self.pick(list(self.contents))
                if self.chance(0.5):
                    records.append(["X", p])
                    del self.contents[p]
                else:
                    self.contents[p] = self.content()
                    records.append(["N", p, self.contents[p]])
        if self.chance(0.5):
            records.append(self.scheduler())
        return records


def main():
    oracle = sys.argv[1]
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 400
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
