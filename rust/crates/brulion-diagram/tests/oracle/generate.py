#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt: Mermaid sources and what the C++ diagram module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here compiled with src/core/diagram/*.cpp (see its header). Each line
of the fixture: the source as hex, a tab, "<kind> <error code or -1> <line>", a tab, the SHA-256
of the whole answer (kind, type, error detail and the SVG with both palettes). With a dump folder
the answers are also written there (one file each) to compare by eye.

The corpus: every string literal of tests/core/diagram/*.cpp as a source of its own and after a
`graph TD`, `flowchart LR`, `sequenceDiagram` or `pie` header, and generated diagrams (seeded):
flowcharts with shapes, links of every kind, subgraphs, styles and classes; sequence diagrams with
every arrow, notes, blocks, boxes and autonumber; pie charts.
"""
import hashlib
import os
import random
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", "..", "..", "..", ".."))
OUT = os.path.join(HERE, "..", "qt_oracle.txt")


def literals(path):
    text = open(path, encoding="utf-8").read()
    out = []
    for m in re.finditer(r'uR"\((.*?)\)"_s|u"((?:[^"\\]|\\.)*)"_s|u"((?:[^"\\]|\\.)*)"', text, re.S):
        if m.group(1) is not None:
            out.append(m.group(1))
            continue
        raw = m.group(2) if m.group(2) is not None else m.group(3)
        try:
            out.append(decode(raw))
        except ValueError:
            pass
    return out


def decode(raw):
    out = []
    i = 0
    while i < len(raw):
        c = raw[i]
        if c != "\\":
            out.append(c)
            i += 1
            continue
        n = raw[i + 1]
        i += 2
        if n in "nrt0\"'\\?":
            out.append({"n": "\n", "r": "\r", "t": "\t", "0": "\0", '"': '"', "'": "'", "\\": "\\", "?": "?"}[n])
        elif n == "x":
            j = i
            while j < len(raw) and raw[j] in "0123456789abcdefABCDEF":
                j += 1
            out.append(chr(int(raw[i:j], 16)))
            i = j
        elif n == "u":
            out.append(chr(int(raw[i:i + 4], 16)))
            i += 4
        elif n == "U":
            out.append(chr(int(raw[i:i + 8], 16)))
            i += 8
        else:
            raise ValueError(n)
    s = "".join(out)
    s.encode("utf-8")  # (lone surrogates: not a source)
    return s


WORDS = ["Start", "Koniec", "Zażółć gęślą jaźń", "Decyzja?", "żółw", "Łódź", "API", "Baza danych", "x",
         "bardzo długa etykieta, która musi się zawinąć w kilka linii tekstu", "😀 emoji", "日本語", "é"]
SHAPES = ["[{}]", "({})", "([{}])", "[[{}]]", "[({})]", "(({}))", "((({})))", ">{}]", "{{{}}}", "{{{{{}}}}}",
          "[/{}/]", "[\\{}\\]", "[/{}\\]", "[\\{}/]", "[\"{}\"]", "@{{ shape: diam, label: \"{}\" }}"]
LINKS = ["-->", "---", "-.->", "-.-", "==>", "===", "~~~", "<-->", "o--o", "x--x", "--->", "---->", "-- {} -->",
         "-->|{}|", "-. {} .->", "== {} ==>", "--o", "--x", "<==>"]


def flowchart(r):
    lines = [r.choice(["graph", "flowchart"]) + " " + r.choice(["TD", "TB", "BT", "LR", "RL", ""])]
    nodes = ["n%d" % i for i in range(r.randint(1, 9))]
    depth = 0
    for _ in range(r.randint(1, 14)):
        roll = r.random()
        if roll < 0.12 and depth < 3:
            lines.append("subgraph " + r.choice(["s%d" % r.randint(0, 5), "s%d[%s]" % (r.randint(0, 5), r.choice(WORDS)),
                                                  '"%s"' % r.choice(WORDS), ""]))
            depth += 1
            if r.random() < 0.3:
                lines.append("direction " + r.choice(["LR", "TB", "RL", "BT"]))
        elif roll < 0.2 and depth > 0:
            lines.append("end")
            depth -= 1
        elif roll < 0.25:
            lines.append("style %s fill:%s,stroke:%s,stroke-width:%dpx%s" % (
                r.choice(nodes), r.choice(["#f9f", "#ccffcc", "red", "rgb(10,20,30)", "rgba(1,2,3,0.5)", "#12345678"]),
                r.choice(["#333", "navy", "none"]), r.randint(0, 5), r.choice(["", ",color:#fff", ",stroke-dasharray: 5 5"])))
        elif roll < 0.3:
            lines.append("classDef c%d fill:%s,font-weight:bold" % (r.randint(0, 2), r.choice(["#fee", "#efe", "teal"])))
            lines.append("class %s c%d" % (",".join(r.sample(nodes, min(2, len(nodes)))), r.randint(0, 2)))
        elif roll < 0.34:
            lines.append("linkStyle %s stroke:%s,stroke-width:%d" % (r.choice(["0", "1,2", "default"]),
                                                                     r.choice(["#f00", "blue"]), r.randint(1, 4)))
        else:
            parts = []
            for k in range(r.randint(1, 4)):
                node = r.choice(nodes)
                if r.random() < 0.4:
                    node += r.choice(SHAPES).format(r.choice(WORDS))
                if r.random() < 0.1:
                    node += ":::c%d" % r.randint(0, 2)
                if r.random() < 0.15:
                    node += " & " + r.choice(nodes)
                parts.append(node)
                if k + 1 < r.randint(1, 4) or len(parts) == 1:
                    parts.append(" " + r.choice(LINKS).format(r.choice(WORDS)) + " ")
            text = "".join(parts).strip()
            for link in LINKS:
                if text.endswith(link.split(" ")[0]):
                    text += " " + r.choice(nodes)
            lines.append(text)
    lines += ["end"] * depth
    return "\n".join(lines)


ARROWS = ["->", "-->", "->>", "-->>", "-x", "--x", "-)", "--)", "<<->>", "<<-->>"]


def sequence(r):
    people = ["Ala", "Bob", "Ćma", "Żaneta", "Server", "DB"][: r.randint(1, 6)]
    lines = ["sequenceDiagram"]
    if r.random() < 0.3:
        lines.append("autonumber" + r.choice(["", " 10", " 5 5", " off"]))
    if r.random() < 0.2:
        lines.append("title " + r.choice(WORDS))
    for p in people:
        if r.random() < 0.4:
            lines.append("%s %s as %s" % (r.choice(["participant", "actor"]), p, r.choice(WORDS)))
    if r.random() < 0.2:
        lines.append("box %s Zespół" % r.choice(["Aqua", "#eef", "rgb(200,220,240)", ""]))
        lines.append("participant " + people[0])
        lines.append("end")
    opened = 0
    for _ in range(r.randint(1, 16)):
        roll = r.random()
        a, b = r.choice(people), r.choice(people)
        if roll < 0.55:
            lines.append("%s%s%s%s: %s" % (a, r.choice(ARROWS), r.choice(["", "+", "-"]), b, r.choice(WORDS)))
        elif roll < 0.67:
            place = r.choice(["right of %s" % a, "left of %s" % a, "over %s" % a, "over %s,%s" % (a, b)])
            lines.append("Note %s: %s" % (place, r.choice(WORDS)))
        elif roll < 0.75 and opened < 3:
            kw = r.choice(["loop", "alt", "opt", "par", "critical", "break", "rect"])
            lines.append(kw + " " + (r.choice(["rgb(200, 150, 255)", "#efe"]) if kw == "rect" else r.choice(WORDS)))
            opened += 1
        elif roll < 0.8 and opened > 0:
            lines.append(r.choice(["else", "and", "option"]) + " " + r.choice(WORDS))
        elif roll < 0.88 and opened > 0:
            lines.append("end")
            opened -= 1
        else:
            lines.append(r.choice(["activate", "deactivate"]) + " " + a)
    lines += ["end"] * opened
    return "\n".join(lines)


def pie(r):
    lines = ["pie" + r.choice(["", " showData", " title Wydatki", " showData title Budżet"])]
    for _ in range(r.randint(1, 8)):
        lines.append('"%s" : %s' % (r.choice(WORDS), r.choice(
            [str(r.randint(1, 100)), "%.3f" % r.uniform(0, 50), "1e3", "0.5", "0", "1234567890125", "42.25"])))
    return "\n".join(lines)


def corpus():
    sources = []
    for name in ("tst_diagram.cpp", "tst_diagram_layout.cpp"):
        for lit in literals(os.path.join(REPO, "tests", "core", "diagram", name)):
            sources.append(lit)
            for header in ("graph TD\n", "flowchart LR\n", "sequenceDiagram\n", "pie\n"):
                sources.append(header + lit)
    r = random.Random(20261204)
    for _ in range(250):
        sources.append(flowchart(r))
    for _ in range(150):
        sources.append(sequence(r))
    for _ in range(60):
        sources.append(pie(r))
    seen = set()
    out = []
    for s in sources:
        if s not in seen and len(s.encode("utf-16-le")) // 2 <= 100 * 1024 + 10:
            seen.add(s)
            out.append(s)
    return out


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    sources = corpus()
    data = "".join(s.encode("utf-8").hex() + "\n" for s in sources).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(sources)
    if dump:
        os.makedirs(dump, exist_ok=True)
    with open(OUT, "w") as out:
        for i, (s, line) in enumerate(zip(sources, lines)):
            answer = bytes.fromhex(line)
            head = answer.split(b"\n", 1)[0].decode()
            out.write("%s\t%s\t%s\n" % (s.encode("utf-8").hex(), head, hashlib.sha256(answer).hexdigest()))
            if dump:
                open(os.path.join(dump, "%04d.txt" % i), "wb").write(answer)
    print("%d sources" % len(sources))


if __name__ == "__main__":
    main()
