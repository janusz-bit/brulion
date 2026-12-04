#!/usr/bin/env python3
"""Writes tests/qt_oracle_vault.txt.gz: sessions of VaultIndex operations and the SHA-256 of what
the C++ index shows after each checkpoint.

    python3 -I tests/oracle_vault/generate.py <the built oracle> [<sessions>] [<dump folder>]

The oracle is `oracle.cpp` here (built by build.sh), run with TZ=UTC. A session's script is a list
of records (fields joined by U+001F, records by U+001E): probes first — QY query, TG link target,
FR the note a probe is written in, PF suggestion prefix, SR search query, FO folder, ID block or
task id, PV property-value prefix, MV a set of moves (from, to, from, to, …) — then operations: CF
journals folder, UP update, RM remove, RN rename, BB/EB begin/end batch (1 = Links::AtEnd), RS
reserve sequence numbers, PR update a note prepared elsewhere (sequence offset or "-"), PX one
prepared with another journals folder (parsed again on the merge), CT the default reminder time,
DU dump.
Each fixture line: the script as hex, a tab, the dumps' hashes joined by ','.

The corpus (seeded): vaults of 5–60 notes in nested folders — Polish names, NFD and case variants,
duplicate base names, emoji — with aliases, tags of every form, links of every kind, block ids
and references, tasks with dates, priorities, dependencies and logbooks, reminders, journals,
```query blocks, page properties, attachments, ignored paths and conflict copies; then edits,
removes, renames (also a folder's files), config changes, batches and prepared notes.
"""
import gzip
import json
import os
import random
import unicodedata
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle_vault.txt.gz")
F = "\x1f"
R = "\x1e"

FOLDERS = ["", "", "Projekty", "projekty", "Projekty/Dom", "Ludzie", "Archiwum/Stare", "Zakupy",
           "Notatki/Żółw", "Archiwum", "Firma/Klienci", "firma/Klienci", "Káwa", "🦕 Dino"]
NAMES = ["Dom", "Budżet", "Jan Kowalski", "Remont", "Zakupy", "Plan", "Żółw", "ŻÓŁW", "zółw", "Notatki",
         "Spotkanie 14.10", "Dr. Smith", "Łódź", "Káwa", "Kawa", "Indeks", "C#", "Lista zakupów",
         "Adam", "Firma", "Raport", "🦕 Dino", "Ąę", "Mieszkanie", "Ten", "TODO", "Praca", "Dom Jana"]
ATTACH = ["salon.png", "plan.pdf", "Foto.PNG", "nagranie.mp3", "Dom.png", "dokument.docx", "Dr. Smith"]
WORDS = ["Zażółć", "gęślą", "jaźń", "dom", "Dom", "remont", "kupić", "farbę", "żółw", "Jan", "Kowalski",
         "spotkanie", "plan", "raport", "🦕", "ąę", "Łódź", "kawa", "Káwa", "budżet", "Remont", "x",
         "lista", "zakupów", "Dom Jana", "Janek", "przegląd", "á", "Żółw"]
TAGS = ["#praca", "#Praca", "#zakupy", "#dom", "#Dom", "#praca/raporty", "#Remont/Łazienka", "#[[Lista zakupów]]",
        "#żółw", "#Projekty/Dom", "#trening", "#projekty", "#🦕", "#ąę", "#Mieszkanie", "#jan-kowalski"]
DATES = ["2026-10-10", "2026-10-13", "2026-10-14", "2026-10-15", "2026-10-18", "2026-10-20", "2026-11-02",
         "2026-10-11", "2026-10-12"]


class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed)
        self.paths = []

    def pick(self, xs):
        return self.r.choice(xs)

    def chance(self, p):
        return self.r.random() < p

    def name_path(self):
        folder = self.pick(FOLDERS)
        name = self.pick(NAMES)
        p = (folder + "/" if folder else "") + name + ".md"
        if self.chance(0.05):
            p = p[:-3] + ".markdown"
        return p

    def journal_path(self, folder="journals"):
        return f"{folder}/{self.pick(DATES)}.md"

    def target(self):
        """A link target as written."""
        kind = self.r.randrange(10)
        if kind == 0 and self.paths:
            p = self.pick(self.paths)
            return p[:-3] if p.endswith(".md") else p
        if kind == 1:
            return "../" + self.pick(NAMES)
        if kind == 2:
            return "./" + self.pick(NAMES)
        if kind == 3:
            return "/" + self.pick(FOLDERS + [""]).strip("/") + "/" + self.pick(NAMES)
        if kind == 4:
            return self.pick(ATTACH)
        if kind == 5:
            return self.pick(FOLDERS[2:]) + "/" + self.pick(NAMES)
        if kind == 6:
            return self.pick(NAMES).lower()
        if kind == 7:
            return "Nieistniejąca " + self.pick(NAMES)
        return self.pick(NAMES)

    def link(self):
        t = self.target()
        k = self.r.randrange(9)
        if k == 0:
            return f"[[{t}|{self.pick(WORDS)}]]"
        if k == 1:
            return f"[[{t}#{self.pick(WORDS)}]]"
        if k == 2:
            return f"![[{t}]]"
        if k == 3:
            dest = t.replace(" ", "%20")
            if not dest.endswith((".md", ".png", ".pdf")) and self.chance(0.5):
                dest += ".md"
            return f"[{self.pick(WORDS)}]({dest})"
        if k == 4:
            return f"(({self.pick(self.ids)}))"
        if k == 5:
            return f"[[{t}#^{self.pick(self.ids)}]]"
        if k == 6:
            return "https://example.com/" + self.pick(NAMES).replace(" ", "")
        return f"[[{t}]]"

    def words(self, n):
        out = []
        for _ in range(n):
            x = self.r.randrange(10)
            if x == 0:
                out.append(self.link())
            elif x == 1:
                out.append(self.pick(TAGS))
            elif x == 2:
                out.append("`" + self.pick(WORDS) + "`")
            else:
                out.append(self.pick(WORDS))
        return " ".join(out)

    def task(self):
        status = self.pick(["[ ]", "[x]", "[/]", "[-]", "[>]", "TODO", "DOING", "DONE", "[ ]", "[ ]"])
        parts = [status, self.words(self.r.randrange(1, 4))]
        if self.chance(0.5):
            parts.append("📅 " + self.pick(DATES))
        if self.chance(0.2):
            parts.append("⏳ " + self.pick(DATES))
        if self.chance(0.15):
            parts.append("🛫 " + self.pick(DATES))
        if self.chance(0.1):
            parts.append("➕ " + self.pick(DATES))
        if self.chance(0.1):
            parts.append("✅ " + self.pick(DATES))
        if self.chance(0.3):
            parts.append(self.pick(["⏫", "🔼", "🔽", "⏬", "🔺", "[#A]", "[#C]"]))
        if self.chance(0.25):
            parts.append("🆔 " + self.pick(self.task_ids))
        if self.chance(0.25):
            parts.append("⛔ " + ",".join(self.r.sample(self.task_ids, self.r.randint(1, 2))))
        if self.chance(0.1):
            parts.append("🔁 every week")
        if self.chance(0.1):
            parts.append("⏰ " + self.pick(DATES) + " 17:30")
        if self.chance(0.2):
            parts.append(self.pick(TAGS))
        line = "- " + " ".join(parts)
        if self.chance(0.12):
            if self.chance(0.5):
                line += "\n  :LOGBOOK:\n  CLOCK: [2026-01-10 Sat 09:00]--[2026-01-10 Sat 10:30] =>  01:30:00\n  :END:"
            else:
                line += "\n  :LOGBOOK:\n  CLOCK: [2026-01-12 Mon 08:00]\n  :END:"
        return line

    def note(self, path):
        lines = []
        if self.chance(0.35):
            lines.append("---")
            if self.chance(0.6):
                lines.append("aliases: [" + ", ".join(self.r.sample(NAMES, self.r.randint(1, 2))) + "]")
            if self.chance(0.5):
                lines.append("tags: [" + ", ".join(t.lstrip("#") for t in self.r.sample(TAGS, 2)) + "]")
            if self.chance(0.5):
                lines.append("status: " + self.pick(["w toku", "W toku", "gotowe", "nowe"]))
            if self.chance(0.4):
                lines.append("koszt: " + self.pick(["120", "12.5", "1 200", "3,5", "abc"]))
            if self.chance(0.3):
                lines.append("termin: " + self.pick(DATES))
            if self.chance(0.3):
                lines.append("up: \"[[" + self.pick(NAMES) + "]]\"")
            if self.chance(0.1):
                lines.append("tasks: ignore")
            lines.append("---")
        elif self.chance(0.25):
            lines.append(self.pick(["alias:: ", "tags:: ", "status:: ", "koszt:: "]) + self.pick(
                ["Janek", "zakupy", "praca, dom", "w toku", "42", "[[Dom]]"]))
            lines.append("")
        if self.chance(0.4):
            lines.append("# " + self.pick(NAMES))
        for _ in range(self.r.randint(1, 9)):
            x = self.r.randrange(12)
            indent = "  " * self.r.randrange(3) if lines and lines[-1].lstrip().startswith("-") else ""
            if x < 3:
                lines.append(indent + self.task())
            elif x == 3:
                lines.append(indent + "- " + self.words(4) + " ^" + self.pick(self.ids))
            elif x == 4:
                lines.append(indent + "- ⏰" + self.pick(["", "!"]) + " " + self.pick(DATES) + " 06:30 " + self.words(2))
            elif x == 5:
                lines.append("```query\n" + self.pick(self.queries) + "\n```")
            elif x == 6:
                lines.append("```\n[[" + self.pick(NAMES) + "]] #nietag\n```")
            elif x == 7:
                lines.append(indent + "- " + self.pick(["id:: ", "status:: ", "koszt:: "]) + self.pick(
                    self.ids + ["w toku", "7"]))
            elif x == 8:
                lines.append(self.words(8 if self.chance(0.7) else 45))
            else:
                lines.append(indent + "- " + self.words(self.r.randint(2, 8)))
        text = "\n".join(lines)
        if self.chance(0.08):
            text = text.replace("\n", "\r\n")
        return text

    def canvas(self):
        """A JSON Canvas file (Obsidian's layout or pretty-printed), now and then a broken one."""
        r = self.r
        if self.chance(0.07):
            return self.pick(['{"nodes": [', '', '[]', '{"nodes": {}}', '{"nodes":[{"id":"a","type":"text"'])
        nodes = []
        for i in range(r.randint(1, 7)):
            x = r.randrange(5)
            node = {"id": f"n{i}" if self.chance(0.9) else "", "x": r.randint(-500, 500), "y": r.randint(-500, 500),
                    "width": 250, "height": 120}
            if x <= 1:
                node["type"] = "text"
                node["text"] = self.pick([self.words(6), self.task(), "# " + self.pick(NAMES) + "\n\n" + self.words(4),
                                          "```\n[[" + self.pick(NAMES) + "]]"])
            elif x == 2:
                node["type"] = "file"
                node["file"] = self.pick(self.paths + ["brak.md"]) if self.paths else "Dom.md"
                if self.chance(0.4):
                    node["subpath"] = self.pick(["#Cele", "#^plan01", "#Żółw"])
            elif x == 3:
                node["type"] = "group"
                node["label"] = self.pick(WORDS)
                if self.chance(0.3):
                    node["background"] = self.pick(ATTACH)
            else:
                node["type"] = "link"
                node["url"] = "https://example.com/" + self.pick(NAMES).replace(" ", "")
            if self.chance(0.2):
                node["color"] = self.pick(["1", "4", "#ff0000"])
            nodes.append(node)
        edges = []
        for i in range(r.randint(0, 3)):
            e = {"id": f"e{i}", "fromNode": self.pick(nodes)["id"], "toNode": self.pick(nodes)["id"]}
            if self.chance(0.5):
                e["label"] = self.words(2)
            edges.append(e)
        doc = {"nodes": nodes, "edges": edges}
        if self.chance(0.5):
            return json.dumps(doc, ensure_ascii=False, indent="\t")
        lines = ",\n\t\t".join(json.dumps(n, ensure_ascii=False, separators=(",", ":")) for n in nodes)
        elines = ",\n\t\t".join(json.dumps(e, ensure_ascii=False, separators=(",", ":")) for e in edges)
        return '{\n\t"nodes":[\n\t\t' + lines + '\n\t],\n\t"edges":[\n\t\t' + elines + '\n\t]\n}'

    def query(self):
        parts = []
        if self.chance(0.6):
            parts.append("type:" + self.pick(["tasks", "blocks", "pages", "reminders", "zadania"]))
        for _ in range(self.r.randint(0, 3)):
            x = self.r.randrange(16)
            if x == 0:
                parts.append("status:" + self.pick(["todo", "open", "done", "doing,cancelled", "otwarte", "all"]))
            elif x == 1:
                parts.append(self.pick(["", "-"]) + "tag:" + self.pick(["praca", "zakupy", "dom", "projekty", "trening"]))
            elif x == 2:
                parts.append("due:" + self.pick(["<=+7d", "overdue", "none", "any", "this-week", "today..+3d", ">2026-10-13"]))
            elif x == 3:
                parts.append("page:" + self.pick(["Dom", "this", "Projekty/*", "*ó*", "Remont", "\"Lista zakupów\""]))
            elif x == 4:
                parts.append("path:" + self.pick(["Projekty/", "journals/", "archiwum", "./Ludzie", "*/Dom*"]))
            elif x == 5:
                parts.append("ref:" + self.pick(["Dom", "[[Jan Kowalski]]", "this", "Remont", "Żółw"]))
            elif x == 6:
                parts.append(self.pick(["żółw", "\"plan remontu\"", "dom", "-kawa"]))
            elif x == 7:
                parts.append("sort:" + self.pick(["due", "-priority", "page", "path,-due", "status", "koszt::", "date"]))
            elif x == 8:
                parts.append("group:" + self.pick(["page", "due", "tag", "status", "priority", "date", "status::"]))
            elif x == 9:
                parts.append("limit:" + str(self.r.randint(1, 30)))
            elif x == 10:
                parts.append("priority:" + self.pick(["high", "none", "highest,low"]))
            elif x == 11:
                parts.append("koszt::" + self.pick([">100", "<=12.5", "10..200", "none", "any"]))
            elif x == 12:
                parts.append("status::" + self.pick(["\"w toku\"", "gotowe", "w*", "[[Dom]]"]))
            elif x == 13:
                parts.append("is:" + self.pick(["blocked", "blocking", "running", "tracked"]))
            elif x == 14:
                parts.append("remind:" + self.pick(["overdue", "today", "any"]))
            else:
                parts.append(self.pick(TAGS) if self.chance(0.5) else "[[" + self.pick(NAMES) + "]]")
        return " ".join(parts)

    def session(self):
        r = self.r
        self.ids = ["plan01", "koszty", "a1b2c3", "x-9", "żółw", "Ab12"]
        self.task_ids = ["t1", "t2", "t3", "abc", "zad"]
        self.queries = [self.query() for _ in range(6)]
        count = r.randint(5, 60 if self.chance(0.2) else 25)
        notes = {}
        while len(notes) < count:
            p = self.journal_path() if self.chance(0.25) else self.name_path()
            if self.chance(0.03):
                p = self.pick([".obsidian/x.md", "Dom.sync-conflict-20261014-101010-ABC.md",
                               "Dom (conflict 2026-10-14).md", ".trash/Dom.md"])
            if self.chance(0.1):
                p = p.replace("ó", "ó") if "ó" in p else p
            self.paths.append(p)
            notes[p] = None
        for _ in range(r.randint(0, 3) if self.chance(0.6) else 0):
            c = (self.pick(FOLDERS) + "/" if self.chance(0.5) else "") + self.pick(NAMES) + self.pick(
                [".canvas", ".canvas", ".CANVAS"])
            c = c.lstrip("/")
            self.paths.append(c)
            notes[c] = None
        for p in notes:
            notes[p] = self.canvas() if p.lower().endswith(".canvas") else self.note(p)
        attachments = [(self.pick(FOLDERS) + "/" if self.chance(0.5) else "") + self.pick(ATTACH)
                       for _ in range(r.randint(0, 4))]
        recs = []
        for q in self.queries:
            recs.append(("QY", q))
        froms = r.sample(list(notes), min(3, len(notes)))
        for f in froms:
            recs.append(("FR", f))
        for _ in range(8):
            t = self.target()
            if self.chance(0.2):
                t = "  [[" + t + "]]  "
            recs.append(("TG", t))
        for _ in range(4):
            recs.append(("PF", self.pick(["", "dom", "zol", "Ż", "proj/d", "jan k", "#pra", "remot", "🦕", "dom ja",
                                          "lista zak", "x"])))
        for _ in range(3):
            recs.append(("SR", self.pick(["dom", "żółw", "kupic farbe", "plan remontu", "jan", "remnot", "zolw dom",
                                          "🦕", "spotkanie 14", "raport praca"])))
        for _ in range(3):
            recs.append(("FO", self.pick(FOLDERS[1:] + ["/Projekty/", "PROJEKTY", "Archiwum/stare", "brak"])))
        for _ in range(3):
            recs.append(("ID", self.pick(self.ids + self.task_ids + ["((plan01))", "^koszty"])))
        recs.append(("PV", ""))
        recs.append(("PV", self.pick(["w", "gl", "1", "zó"])))
        files = list(notes) + attachments
        for _ in range(r.randint(1, 4)):
            moves = []
            kind = r.randrange(4)
            if kind == 0 and any("/" in f for f in files):
                # A folder moved: every file under it.
                folder = self.pick([f.rsplit("/", 1)[0] for f in files if "/" in f])
                to = self.pick(FOLDERS[1:] + [folder.lower(), "Archiwum/" + folder])
                for f in files:
                    if f.startswith(folder + "/"):
                        moves += [f, to + f[len(folder):]]
            else:
                for _ in range(r.randint(1, 3)):
                    src = self.pick(files) if files else "x.md"
                    head, _, name = src.rpartition("/")
                    ext = "." + name.rsplit(".", 1)[1] if "." in name else ""
                    x = r.randrange(5)
                    if x == 0:
                        dst = self.pick(FOLDERS[1:]) + "/" + name
                    elif x == 1:
                        dst = (head + "/" if head else "") + self.pick(NAMES) + ext
                    elif x == 2:
                        dst = src.lower() if src != src.lower() else src.upper()
                    elif x == 3:
                        dst = self.pick(files) if files else "y.md"
                    else:
                        dst = self.name_path() if src.endswith(".md") else self.pick(ATTACH)
                    moves += [src, dst]
            recs.append(tuple(["MV"] + moves))
        # The vault arrives: one by one, or in an AtEnd batch, or prepared elsewhere.
        mode = r.randrange(3)
        items = list(notes.items())
        r.shuffle(items)
        if mode == 1:
            recs.append(("BB", "1"))
        if mode == 2:
            recs.append(("RS", str(len(items))))
        for i, (p, c) in enumerate(items):
            if mode == 2 and self.chance(0.8):
                recs.append(("PR", p, c, str(i) if self.chance(0.8) else "-"))
            else:
                recs.append(("UP", p, c))
        for a in attachments:
            recs.append(("UP", a, ""))
        if mode == 1:
            recs.append(("EB", "1"))
        recs.append(("DU",))
        for _ in range(r.randint(3, 10)):
            x = r.randrange(9)
            live = list(notes)
            if x < 3 and live:
                p = self.pick(live)
                if p.lower().endswith(".canvas"):
                    notes[p] = self.canvas()
                else:
                    notes[p] = self.note(p) if self.chance(0.7) else notes[p] + "\n- " + self.words(5)
                recs.append(("UP", p, notes[p]))
            elif x == 3:
                p = self.name_path()
                notes[p] = self.note(p)
                recs.append(("UP", p, notes[p]))
            elif x == 4 and live:
                p = self.pick(live)
                del notes[p]
                recs.append(("RM", p))
            elif x == 5 and live:
                p = self.pick(live)
                q = self.name_path() if self.chance(0.6) else p.lower()
                c = notes.pop(p)
                notes[q] = c
                recs.append(("RN", p, q, c))
            elif x == 6 and live:
                # A folder's files renamed one by one in a batch.
                folder = self.pick([p.rsplit("/", 1)[0] for p in live if "/" in p] or ["Projekty"])
                to = self.pick(FOLDERS[1:])
                recs.append(("BB", self.pick(["0", "1"])))
                end = recs[-1][1]
                for p in [p for p in live if p.startswith(folder + "/")]:
                    q = to + p[len(folder):]
                    c = notes.pop(p)
                    notes[q] = c
                    recs.append(("RN", p, q, c))
                recs.append(("EB", end))
            elif x == 7:
                if self.chance(0.3):
                    recs.append(("CT", self.pick(["08:15", "09:00", "21:45"])))
                elif self.chance(0.3) and live:
                    p = self.pick(live)
                    notes[p] = self.note(p)
                    recs.append(("PX", p, notes[p], self.pick(["Dziennik", "journals2"])))
                else:
                    recs.append(("CF", self.pick(["journals", "Dziennik", "journals", "pages/journals"])))
            elif x == 8 and attachments:
                a = self.pick(attachments)
                recs.append(("RM", a) if self.chance(0.5) else ("RN", a, self.pick(ATTACH), ""))
            recs.append(("DU",))
        return R.join(F.join(rec) for rec in recs)


def main():
    oracle = sys.argv[1]
    sessions = int(sys.argv[2]) if len(sys.argv) > 2 else 400
    dump = sys.argv[3] if len(sys.argv) > 3 else None
    seed = int(os.environ.get("ORACLE_SEED", "20261204"))
    scripts = [Gen(seed + i).session() for i in range(sessions)]
    env = dict(os.environ, TZ="UTC", LC_ALL="C")
    if dump:
        env["ORACLE_DUMP"] = dump
    proc = subprocess.run([oracle], input="".join(s.encode().hex() + "\n" for s in scripts).encode(),
                          capture_output=True, env=env, check=True)
    lines = proc.stdout.decode().splitlines()
    assert len(lines) == len(scripts), (len(lines), len(scripts))
    with gzip.open(OUT, "wt", encoding="ascii") as out:
        for s, h in zip(scripts, lines):
            out.write(s.encode().hex() + "\t" + h + "\n")
    print(f"{len(scripts)} sessions, {sum(len(h.split(',')) for h in lines)} dumps -> {OUT}")


if __name__ == "__main__":
    main()
