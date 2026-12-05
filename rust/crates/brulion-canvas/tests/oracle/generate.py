#!/usr/bin/env python3
"""Writes tests/qt_oracle.txt.gz: inputs of the canvas module and what the C++ module made of them.

    python3 -I tests/oracle/generate.py <the built oracle> [<dump folder>]

The oracle is `oracle.cpp` here linked with the C++ module (see its header). Each line of the
fixture: the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (the format
`oracle.cpp` and `tests/qt_oracle.rs` share). With a dump folder the answers are also written
there (`NNNN.txt`).

The corpus (seeded): canvases in every layout (Obsidian's one node per line, pretty-printed with
two or four spaces, compact, a BOM with CRLF, odd whitespace), with unknown keys (the Advanced
Canvas plugin's styleAttributes, zIndex, portals, the root's metadata), duplicate keys, ids
missing, repeated or written as numbers, values of the wrong type, numbers with fractions,
exponents, -0, overflows and underflows, escapes (Polish letters, surrogate pairs; no
lone surrogates: they read as U+FFFD here), Polish text, emoji and Markdown in the cards; each read, drawn, edited by seeded
scripts (the same LCG in both), merged, rewritten; mutations of them (mostly broken JSON); clipboard
fragments; card lines; JSON numbers and strings; paths, subpaths and colours.
"""
import gzip
import re
import hashlib
import json
import os
import random
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle.txt.gz")
rng = random.Random(20261204)
F = "\x1f"

TEXTS = ["Zażółć gęślą jaźń", "# Plan\n\n- [ ] zamówić płytki 📅 2026-11-21\n- kupić **farbę**\n\nZobacz [[Budżet domowy]] i #remont",
         "", "```js\nlet a = 1", "$$\nx^2", "<!-- komentarz", "---\ntags: [x]\naliases: [Inna]\n---\nkey:: value",
         "- [ ] zadanie ⏰ 2026-11-21 09:00 ^blok1", "Zobacz [[Dom]]\r\n\r\n", "> cytat\n>> głębiej",
         "😀 emoji 🦕 i ŁÓDŹ", "a" * 300, "słowo " * 80, "## Nagłówek\n\n1) jeden\n2. dwa\n   * trzy", "\t\n  \n",
         "[link](https://example.com/a b) <https://x.pl>", "\"cudzysłów\" \\ / \t \u0001 \u007f", "x\n```\n```\n~~~~\nkod",
         "[[Projekty/Kuchnia.md#Szafki|szafki]] ![[a.png]] ((abc123))", "#tag/pod #Zażółć", "${x}$ i $$y$$",
         "😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀", "\u0085 NEL? nie", "- [x] gotowe\n- [-] anulowane"]
FILES = ["Projekty/Kuchnia.md", "assets/płytki.jpg", "a.png", "b.png", "C#.md", "a/[Szkic] 1.png", "Inny.canvas",
         "", "  spacje.md  ", "dok.PDF", "Projekty/Żółw/Plan.MD", "x|y.md", "^daszek.md", "folder/"]
SUBPATHS = ["", "#Szafki", "Ogród", "#^abc", "#a|b", "#", "  #Nagłówek  ", "#a]b"]
URLS = ["https://example.com/żółw", "nie adres", "mailto:a@b.pl", "https://a b", "", "http://[::1]/x",
        "  https://x.pl/?q=1  ", "ftp://a>b", "javascript:alert(1)", "https://xn--zw-bia.pl", "//bez-schematu"]
LABELS = ["Remont kuchni", "", "  Długa   etykieta\tz  odstępami  ", "<b>&</b>", "Etap 1", "😀" * 120, "ą\nę"]
COLORS = ["", "1", "2", "3", "4", "5", "6", "7", "#ABC", "#ff8800", "#FF880", "red", " 3 ", "#ggg"]
SIDES = ["", "top", "right", "bottom", "left", "diagonal"]
ENDS = ["", "none", "arrow", "both"]
SHAPES = ["pill", "circle", "diamond", "parallelogram", "predefined-process", "document", "database", "star", ""]
BORDERS = ["dashed", "dotted", "invisible", "solid", ""]
ALIGNS = ["center", "right", "justify", ""]
NUMBERS = ["0", "-0", "12.5", "-0.25", "1e2", "1E+3", "1e999", "-1e999", "1e-999", "5e-324", "1.7976931348623157e308",
           "123456789012", "0.1", "-15", "10000001", "-20000000", "3.14159265358979", "01", "2.5e-7"]


def num():
    if rng.random() < 0.6:
        return str(rng.randint(-1500, 1500))
    return rng.choice(NUMBERS)


def jstr(s):
    """A JSON string, sometimes with escapes."""
    r = rng.random()
    if r < 0.6:
        return json.dumps(s, ensure_ascii=False)
    if r < 0.8:
        return json.dumps(s, ensure_ascii=True)
    out = '"'
    for ch in s:
        c = ord(ch)
        roll = rng.random()
        if ch in '"\\':
            out += "\\" + ch
        elif c < 0x20:
            out += "\\u%04x" % c
        elif roll < 0.1 and c > 0xFFFF:
            c -= 0x10000
            out += "\\u%04X\\u%04x" % (0xD800 + (c >> 10), 0xDC00 + (c & 0x3FF))
        elif roll < 0.15:
            out += "\\u%04x" % c if c <= 0xFFFF else ch
        elif roll < 0.18 and ch == "/":
            out += "\\/"
        else:
            out += ch
    if rng.random() < 0.15:
        out += rng.choice(["\\ud83d\\ude00", "\\uD83D\\uDE00x"])
    return out + '"'


def node_members():
    kind = rng.choice(["text", "text", "file", "file", "link", "group", "diagram", None])
    m = []
    if rng.random() < 0.9:
        m.append(("id", jstr(rng.choice(["n1", "n2", "a", "b", "5b4c2f0e9a1d3c7e", "żółw", ""])) if rng.random() < 0.85
                  else rng.choice(["7", "-3", "1.5", "null"])))
    if kind is not None:
        m.append(("type", jstr(kind)))
    if kind in ("text", "diagram") or rng.random() < 0.1:
        m.append(("text", jstr(rng.choice(TEXTS)) if rng.random() < 0.95 else rng.choice(["null", "5", "true"])))
    if kind == "file" or rng.random() < 0.05:
        m.append(("file", jstr(rng.choice(FILES))))
        if rng.random() < 0.5:
            m.append(("subpath", jstr(rng.choice(SUBPATHS))))
        if rng.random() < 0.1:
            m.append(("portal", "true"))
    if kind == "link" or rng.random() < 0.05:
        m.append(("url", jstr(rng.choice(URLS))))
    for k in ["x", "y", "width", "height"]:
        if rng.random() < 0.95:
            m.append((k, num() if rng.random() < 0.95 else jstr("10")))
    if rng.random() < 0.4:
        m.append(("color", jstr(rng.choice(COLORS)) if rng.random() < 0.9 else "3"))
    if kind == "group" or rng.random() < 0.05:
        if rng.random() < 0.8:
            m.append(("label", jstr(rng.choice(LABELS))))
        if rng.random() < 0.4:
            m.append(("background", jstr(rng.choice(FILES))))
            m.append(("backgroundStyle", jstr(rng.choice(["cover", "ratio", "repeat", "zły"]))))
    if rng.random() < 0.3:
        style = {}
        if rng.random() < 0.7:
            style["shape"] = rng.choice(SHAPES)
        if rng.random() < 0.5:
            style["border"] = rng.choice(BORDERS)
        if rng.random() < 0.4:
            style["textAlign"] = rng.choice(ALIGNS)
        text = json.dumps(style, ensure_ascii=False)
        if rng.random() < 0.1:
            text = rng.choice(['"pill"', "[1]", '{"shape":"pill","shape":"circle"}', '{"border":7}', "{}"])
        m.append(("styleAttributes", text))
    if rng.random() < 0.15:
        m.append(("zIndex", str(rng.randint(-3, 9))))
    if rng.random() < 0.05 and m:
        m.insert(rng.randrange(len(m)), rng.choice(m))  # a duplicate key
    if rng.random() < 0.1:
        rng.shuffle(m)
    return m


def edge_members(ids):
    m = []
    if rng.random() < 0.9:
        m.append(("id", jstr(rng.choice(["e1", "e2", "x", ""]))))
    m.append(("fromNode", jstr(rng.choice(ids + ["brak"]))))
    if rng.random() < 0.6:
        m.append(("fromSide", jstr(rng.choice(SIDES))))
    if rng.random() < 0.2:
        m.append(("fromEnd", jstr(rng.choice(ENDS))))
    m.append(("toNode", jstr(rng.choice(ids + ["brak"]))))
    if rng.random() < 0.6:
        m.append(("toSide", jstr(rng.choice(SIDES))))
    if rng.random() < 0.3:
        m.append(("toEnd", jstr(rng.choice(ENDS))))
    if rng.random() < 0.3:
        m.append(("color", jstr(rng.choice(COLORS))))
    if rng.random() < 0.3:
        m.append(("label", jstr(rng.choice(LABELS))))
    if rng.random() < 0.1:
        m.append(("styleAttributes", '{"path":"dotted"}'))
    return m


def obj(members, style):
    """An object in a layout: compact, spaced, or pretty with an indent."""
    kind, indent, sep = style
    if kind == "compact":
        return "{" + ",".join(json.dumps(k) + sep + v for k, v in members) + "}"
    if kind == "spaced":
        return "{ " + ", ".join(json.dumps(k) + sep + v for k, v in members) + " }"
    if not members:
        return "{}"
    inner = indent + indent
    return "{\n" + ",\n".join(inner + json.dumps(k) + sep + v for k, v in members) + "\n" + indent + "}"


def canvas_text():
    nodes = [node_members() for _ in range(rng.randint(0, 9))]
    ids = []
    for n in nodes:
        for k, v in n:
            if k == "id":
                try:
                    ids.append(json.loads(v))
                except Exception:
                    pass
    ids = [i for i in ids if isinstance(i, str) and not any(0xD800 <= ord(c) < 0xE000 for c in i)] or ["n1"]
    edges = [edge_members(ids) for _ in range(rng.randint(0, 6))]
    layout = rng.choice(["obsidian", "obsidian", "pretty2", "pretty4", "compact", "crlf", "odd"])
    if layout == "obsidian":
        style, lead, nl = ("compact", "", ":"), "\t", "\n"
    elif layout == "pretty2":
        style, lead, nl = ("pretty", "  ", ": "), "  ", "\n"
    elif layout == "pretty4":
        style, lead, nl = ("pretty", "    ", ": "), "    ", "\n"
    elif layout == "compact":
        style, lead, nl = ("compact", "", ":"), "", ""
    elif layout == "crlf":
        style, lead, nl = ("spaced", "", ": "), "  ", "\r\n"
    else:
        style, lead, nl = ("spaced", "", " : "), " \t", "\n \n"

    def array(items):
        if not items:
            return "[]"
        if not nl:
            return "[" + ",".join(items) + "]"
        if style[0] == "pretty":
            return "[" + nl + ("," + nl).join(lead + lead + i.replace("\n", "\n" + lead) for i in items) + nl + lead + "]"
        return "[" + nl + ("," + nl).join(lead + lead + i for i in items) + nl + lead + "]"

    root = []
    if rng.random() < 0.15:
        root.append(("metadata", '{"version":"1.0-1.0","frontmatter":{"tags":["projekt"]}}'))
    if rng.random() < 0.9:
        root.append(("nodes", array([obj(n, style) for n in nodes])))
    if rng.random() < 0.8:
        root.append(("edges", array([obj(e, style) for e in edges])))
    if rng.random() < 0.1:
        rng.shuffle(root)
    sep = style[2]
    if not nl:
        text = "{" + ",".join(json.dumps(k) + sep + v for k, v in root) + "}"
    else:
        text = "{" + ("," + nl).join(nl[:1] + lead + json.dumps(k) + sep + v if i == 0 else lead + json.dumps(k) + sep + v
                                     for i, (k, v) in enumerate(root)) + nl + "}"
    if layout == "crlf" or rng.random() < 0.1:
        text = "\ufeff" + text
    if rng.random() < 0.3:
        text += rng.choice(["\n", "\r\n", "  \n\n"])
    return text


TOKENS = ["{", "}", "[", "]", ",", ":", '"', "\\", "\\u", "\\u00e9", "1e", "-", " ", "\n", "null", "ż", "😀", "\ufeff"]


def mutate(text):
    chars = list(text)
    for _ in range(rng.randint(1, 3)):
        if not chars:
            chars = list(rng.choice(TOKENS))
            continue
        i = rng.randrange(len(chars))
        op = rng.randrange(4)
        if op == 0:
            del chars[i]
        elif op == 1:
            chars[i:i] = list(rng.choice(TOKENS))
        elif op == 2:
            chars[i:i] = chars[i:i + rng.randint(1, 8)]
        else:
            chars = chars[:i]
    return "".join(chars)


FIXED = [
    "", " \n", "{}", "[]", '"canvas"', "null", "{\"nodes\":{}}", "{\"nodes\":[1]}", "{\"edges\":[null]}",
    "{\"x\":" + "[" * 70 + "]" * 70 + "}", "{\"x\":" + "[" * 64 + "]" * 64 + "}", "{\"nodes\":[],}", "{} {}",
    "\ufeff\ufeff{}", "\ufeff  {\"nodes\":[]}  ", "{\"nodes\":[{\"id\":\"a\"}]", "{\"a\":\"\\q\"}", "{\"a\":-}",
    "{\"a\":01.e5}", "{\"a\":.5}", "{\"a\":tru}", "{\"a\":\"\\u12\"}", "{\"a\":\"x\ny\"}",
    '{"nodes":[{"id":7,"type":"text","text":null,"x":"10","y":0,"width":9,"height":9,"color":3}]}',
    '{"nodes":[{"id":"d","x":1,"x":2,"type":"text","text":"a","y":0,"width":9,"height":9}]}',
    '{"nodes":[{"id":"a","type":"text","text":"1"},{"id":"a","type":"text","text":"2"},{"type":"text","text":"3"}]}',
    '{"nodes":[{"id":"q","type":"text","text":"\\"a\\" \\\\ \\/ \\t\\n\\u0105 \\ud83d\\ude00 \\ud800","x":0,"y":0,"width":10,"height":10}]}',
]


def markdown():
    parts = [rng.choice(TEXTS) for _ in range(rng.randint(1, 4))]
    return "\n".join(parts)


def main():
    oracle = sys.argv[1]
    dump = sys.argv[2] if len(sys.argv) > 2 else None
    rows = []
    canvases = FIXED + [canvas_text() for _ in range(900)]
    fixtures_dir = os.path.join(HERE, "..", "common", "mod.rs")
    src = open(fixtures_dir, encoding="utf-8").read()
    for m in re.finditer(r'r##"(.*?)"##', src, re.S):
        canvases.append(m.group(1))
    canvases.append("\ufeff{\r\n  \"nodes\": [\r\n    {\"id\": \"a\", \"type\": \"text\", \"text\": \"ą\", \"x\": 1, \"y\": 2, "
                    "\"width\": 250, \"height\": 60}\r\n  ],\r\n  \"edges\": []\r\n}\r\n")
    # A lone surrogate escape reads as U+FFFD here and as the lone unit in the C++ (a known
    # difference, pinned by the Rust tests): none in the corpus.
    lone = re.compile(r"\\u[dD][89abAB][0-9a-fA-F]{2}(?!\\u[dD][c-fC-F])|(?<![dD][89abAB][0-9a-fA-F]{2})\\u[dD][c-fC-F][0-9a-fA-F]{2}")
    canvases = [c for c in canvases if not lone.search(c)]
    good = []
    for text in canvases:
        rows.append(("read", text))
        rows.append(("rewrite", text))
        if text.strip().startswith("{"):
            good.append(text)
    for text in good:
        rows.append(("svg", text))
        for _ in range(2):
            rows.append(("edit", F.join([text, str(rng.getrandbits(64)), str(rng.randint(1, 14))])))
        if rng.random() < 0.5:
            rows.append(("merge", F.join([text, str(rng.getrandbits(64)), str(rng.getrandbits(64)), str(rng.randint(1, 8))])))
        rows.append(("fragment", text.strip()))
    for _ in range(300):
        rows.append(("files", F.join([rng.choice(good), rng.choice(good), rng.choice(good)])))
    for text in canvases[:600]:
        for _ in range(2):
            mutated = mutate(text)
            if not lone.search(mutated):
                rows.append(("read", mutated))
    for _ in range(400):
        rows.append(("lines", F.join([markdown(), str(rng.randint(-2, 60)), str(rng.randint(-1, 30))])))
    for v in [0.0, -0.0, 1.5, -15.0, 1.5e-7, 1e21, 1e20, 123456.789, 1e-6, 9.99e-7, 5e-324, 1.7976931348623157e308,
              0.1 + 0.2, 100.0, -1e-7, 2.5, 1e300, 123e-20]:
        rows.append(("number", "%016x" % struct.unpack("<Q", struct.pack("<d", v))[0]))
    for _ in range(400):
        bits = rng.getrandbits(64)
        if (bits >> 52) & 0x7FF == 0x7FF and rng.random() < 0.8:
            bits ^= 1 << 62
        rows.append(("number", "%016x" % bits))
    for _ in range(300):
        v = rng.choice([rng.uniform(-1e6, 1e6), rng.randint(-10**9, 10**9) / 100, rng.uniform(-1, 1) * 10 ** rng.randint(-30, 30)])
        rows.append(("number", "%016x" % struct.unpack("<Q", struct.pack("<d", v))[0]))
    for _ in range(200):
        rows.append(("string", "".join(rng.choice(TEXTS + ["\x00", "\x1f", "\x7f", "\u2028", "\ufeff", "\"", "\\", "/"])
                                       for _ in range(rng.randint(0, 4)))))
    for f in FILES + ["Tablica.canvas", "A.CANVAS", "x/.canvas", "canvas/Tablica.md", "Plany/Tablica.CANVAſ",
                      ".canvas", "ż.canvas", "a.canvas/", "zdjęcie.PNG", "plik.zip", "x.Md", "z.webp", "a.svg"]:
        for s in SUBPATHS[:4]:
            rows.append(("misc", F.join([f, s, rng.choice(COLORS + SIDES)])))
    with gzip.open(OUT, "wt", encoding="utf-8") as out:
        proc = subprocess.Popen([oracle], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env={**os.environ, "TZ": "UTC"})
        payload = "".join(mode + " " + text.encode("utf-8", "surrogatepass").hex() + "\n" for mode, text in rows)
        answers, _ = proc.communicate(payload.encode())
        answers = answers.decode().split("\n")
        for i, (mode, text) in enumerate(rows):
            answer = bytes.fromhex(answers[i])
            if dump:
                os.makedirs(dump, exist_ok=True)
                with open(os.path.join(dump, "%04d.txt" % i), "wb") as d:
                    d.write(answer)
            out.write("%s\t%s\t%s\n" % (mode, text.encode("utf-8").hex(), hashlib.sha256(answer).hexdigest()))
    print(len(rows), "rows")


if __name__ == "__main__":
    main()
